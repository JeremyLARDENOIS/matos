#![allow(clippy::unwrap_used)]

use axum::{Extension, Router};
use chrono::Utc;
use matos_auth::{AcceptedClients, FerrisKeyVerifier, Identity};
use matos_common::OrganizationId;
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::agent::SecretToken,
    infrastructure::{
        attachment::{AttachmentStorage, MemoryAttachmentStore},
        crypto::SecretCipher,
        postgres,
    },
};
use matos_handlers::{AppState, Caller};
use serde_json::Value;
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

const HARD_MAX: u64 = 50 * 1024 * 1024;

struct Fixture {
    pool: PgPool,
    organization: Organization,
    state: AppState,
}

async fn fixture() -> Option<Fixture> {
    let url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => return None,
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let id = Uuid::now_v7();
    let slug = format!("test-{}", id.simple());
    let issuer_url = format!("http://idp.test/realms/{slug}");
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(&slug)
    .bind(&issuer_url)
    .execute(&pool)
    .await
    .unwrap();
    let organization = Organization {
        id: OrganizationId(id),
        slug: OrganizationSlug::try_from(slug).unwrap(),
        name: "Test".into(),
        issuer_url,
        created_at: Utc::now(),
    };
    let usecase = MatosUseCase::with_test_policies(pool.clone())
        .with_cipher(SecretCipher::new(&[1u8; 32]).unwrap())
        .with_secrets_cipher(SecretCipher::new(&[2u8; 32]).unwrap())
        .with_attachments(
            AttachmentStorage::Memory(MemoryAttachmentStore::default()),
            HARD_MAX,
        );
    let state = AppState {
        usecase,
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: None,
    };
    Some(Fixture {
        pool,
        organization,
        state,
    })
}

impl Fixture {
    async fn serve(
        &self,
        subject: &str,
        display_name: Option<&str>,
        email: Option<&str>,
        agent: Option<&str>,
    ) -> String {
        self.serve_with_roles(subject, display_name, email, agent, vec![])
            .await
    }

    async fn serve_with_roles(
        &self,
        subject: &str,
        display_name: Option<&str>,
        email: Option<&str>,
        agent: Option<&str>,
        roles: Vec<String>,
    ) -> String {
        let caller = Caller {
            identity: Identity {
                subject: subject.into(),
                issuer: self.organization.issuer_url.clone(),
                client_id: "matos-console".into(),
                username: Some(format!("{subject}-login")),
                email: email.map(str::to_owned),
                display_name: display_name.map(str::to_owned),
                actor: agent.map(|client_id| matos_auth::Actor {
                    sub: "service-account".into(),
                    client_id: Some(client_id.to_owned()),
                    act: None,
                }),
                roles,
                scopes: vec![],
                expires_at: None,
            },
            organization: self.organization.clone(),
            token: SecretToken::new("user-token"),
        };
        let app: Router = matos_handlers_identity::router()
            .layer(Extension(caller))
            .with_state(self.state.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await });
        format!("http://{address}")
    }

    async fn stored(&self, subject: &str) -> Option<(String, Option<String>)> {
        sqlx::query_as(
            "SELECT name, email FROM members WHERE organization_id = $1 AND subject = $2",
        )
        .bind(self.organization.id.0)
        .bind(subject)
        .fetch_optional(&self.pool)
        .await
        .unwrap()
    }
}

async fn get(base: &str, path: &str) -> reqwest::Response {
    reqwest::get(format!("{base}{path}")).await.unwrap()
}

#[tokio::test]
async fn me_records_the_caller_as_a_member_and_refreshes_it_each_time() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let first = fixture
        .serve(
            "claire",
            Some("Claire Martin"),
            Some("claire@acme.test"),
            None,
        )
        .await;
    assert_eq!(get(&first, "/api/v1/me").await.status(), 200);
    assert_eq!(
        fixture.stored("claire").await,
        Some(("Claire Martin".into(), Some("claire@acme.test".into())))
    );

    let renamed = fixture
        .serve("claire", Some("Claire Durand"), None, None)
        .await;
    get(&renamed, "/api/v1/me").await;
    assert_eq!(
        fixture.stored("claire").await,
        Some(("Claire Durand".into(), None))
    );
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM members WHERE organization_id = $1")
        .bind(fixture.organization.id.0)
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn a_member_without_a_display_name_is_named_by_login_then_subject() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let base = fixture.serve("malik", None, None, None).await;
    get(&base, "/api/v1/me").await;
    assert_eq!(
        fixture.stored("malik").await,
        Some(("malik-login".into(), None))
    );
}

#[tokio::test]
async fn an_agent_calling_me_is_not_recorded_as_a_member() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let base = fixture
        .serve("bot", Some("Bot"), None, Some("matos-agent-writer"))
        .await;
    assert_eq!(get(&base, "/api/v1/me").await.status(), 200);
    assert_eq!(fixture.stored("bot").await, None);
}

#[tokio::test]
async fn members_lists_the_organization_by_name_and_refuses_agents() {
    let Some(fixture) = fixture().await else {
        return;
    };
    for (subject, name) in [("b", "Bastien"), ("a", "Alice")] {
        let base = fixture.serve(subject, Some(name), None, None).await;
        get(&base, "/api/v1/me").await;
    }
    let base = fixture.serve("a", Some("Alice"), None, None).await;

    let body: Value = get(&base, "/api/v1/members").await.json().await.unwrap();
    let names: Vec<_> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Alice", "Bastien"]);
    assert_eq!(body["items"][0]["subject"], "a");

    let agent = fixture
        .serve("a", Some("Alice"), None, Some("matos-agent-writer"))
        .await;
    assert_eq!(get(&agent, "/api/v1/members").await.status(), 403);
}

#[tokio::test]
async fn the_attachment_limit_defaults_to_10_mib_and_only_an_admin_changes_it() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let member = fixture.serve("a", Some("Alice"), None, None).await;
    let admin = fixture
        .serve_with_roles("root", Some("Root"), None, None, vec!["matos-admin".into()])
        .await;
    let path = "/api/v1/organization/attachment-limit";
    let put = |base: String, max: u64| async move {
        reqwest::Client::new()
            .put(format!("{base}{path}"))
            .json(&serde_json::json!({ "max_bytes": max }))
            .send()
            .await
            .unwrap()
    };

    let body: Value = get(&member, path).await.json().await.unwrap();
    assert_eq!(body["max_bytes"], 10_485_760);

    assert_eq!(put(member.clone(), 1024).await.status(), 403);
    assert_eq!(put(admin.clone(), HARD_MAX + 1).await.status(), 422);
    assert_eq!(put(admin.clone(), 0).await.status(), 422);
    let updated = put(admin, 2048).await;
    assert_eq!(updated.status(), 200);

    let body: Value = get(&member, path).await.json().await.unwrap();
    assert_eq!(body["max_bytes"], 2048);
}

#[tokio::test]
async fn the_currency_is_stored_with_its_rate_and_only_an_admin_changes_it() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let member = fixture.serve("a", Some("Alice"), None, None).await;
    let admin = fixture
        .serve_with_roles("root", Some("Root"), None, None, vec!["matos-admin".into()])
        .await;
    let path = "/api/v1/organization/currency";
    let put = |base: String, currency: &'static str, rate: f64| async move {
        reqwest::Client::new()
            .put(format!("{base}{path}"))
            .json(&serde_json::json!({ "currency": currency, "usd_rate": rate }))
            .send()
            .await
            .unwrap()
    };

    let body: Value = get(&member, path).await.json().await.unwrap();
    assert_eq!(body["currency"], "USD");
    assert_eq!(body["usd_rate"], 1.0);

    assert_eq!(put(member.clone(), "EUR", 0.9).await.status(), 403);
    assert_eq!(put(admin.clone(), "EUR", 0.0).await.status(), 422);
    assert_eq!(put(admin.clone(), "EUR", -2.0).await.status(), 422);
    assert_eq!(put(admin.clone(), "JPY", 150.0).await.status(), 422);
    assert_eq!(put(admin.clone(), "EUR", 0.9).await.status(), 200);

    let body: Value = get(&member, path).await.json().await.unwrap();
    assert_eq!(body["currency"], "EUR");
    assert_eq!(body["usd_rate"], 0.9);
    assert!(body["usd_rate_updated_at"].is_string());

    let usd = put(admin, "USD", 42.0).await;
    assert_eq!(usd.status(), 200);
    let body: Value = get(&member, path).await.json().await.unwrap();
    assert_eq!(body["currency"], "USD");
    assert_eq!(body["usd_rate"], 1.0);
}

async fn put_notifications(base: &str, body: Value) -> reqwest::Response {
    reqwest::Client::new()
        .put(format!("{base}/api/v1/me/notifications"))
        .json(&body)
        .send()
        .await
        .unwrap()
}

fn notifications(email: Option<&str>, slack: Option<&str>) -> Value {
    serde_json::json!({
        "email": email,
        "email_enabled": email.is_some(),
        "slack_user_id": slack,
        "slack_enabled": slack.is_some(),
        "notify_approvals": true,
        "notify_questions": false,
        "notify_failed_runs": true,
        "include_content": false,
    })
}

#[tokio::test]
async fn a_member_reads_and_saves_their_own_notification_settings_only() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let claire = fixture.serve("claire", Some("Claire"), None, None).await;
    let malik = fixture.serve("malik", Some("Malik"), None, None).await;
    let path = "/api/v1/me/notifications";

    let defaults: Value = get(&claire, path).await.json().await.unwrap();
    assert_eq!(defaults["notify_approvals"], true);
    assert_eq!(defaults["include_content"], false);
    assert_eq!(defaults["slack_enabled"], false);
    assert!(defaults["updated_at"].is_null());

    let saved = put_notifications(
        &claire,
        notifications(Some("claire@acme.test"), Some("U0123ABCD")),
    )
    .await;
    assert_eq!(saved.status(), 200);
    let saved: Value = saved.json().await.unwrap();
    assert_eq!(saved["slack_user_id"], "U0123ABCD");
    assert_eq!(saved["notify_questions"], false);

    let read: Value = get(&claire, path).await.json().await.unwrap();
    assert_eq!(read["email"], "claire@acme.test");
    assert!(read["updated_at"].is_string());
    let other: Value = get(&malik, path).await.json().await.unwrap();
    assert!(other["email"].is_null());
    assert!(other["updated_at"].is_null());
}

#[tokio::test]
async fn invalid_notification_settings_are_refused() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let base = fixture.serve("claire", Some("Claire"), None, None).await;
    for body in [
        notifications(Some("not an email"), None),
        notifications(None, Some("C0123ABCD")),
        notifications(None, Some("u0123abcd")),
        serde_json::json!({
            "email": null,
            "email_enabled": true,
            "slack_user_id": null,
            "slack_enabled": false,
            "notify_approvals": true,
            "notify_questions": true,
            "notify_failed_runs": true,
            "include_content": false,
        }),
    ] {
        assert_eq!(put_notifications(&base, body).await.status(), 422);
    }
}

#[tokio::test]
async fn an_agent_has_no_notification_settings() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let base = fixture
        .serve("claire", Some("Claire"), None, Some("matos-agent-writer"))
        .await;
    assert_eq!(get(&base, "/api/v1/me/notifications").await.status(), 403);
    assert_eq!(
        put_notifications(&base, notifications(None, Some("U0123ABCD")))
            .await
            .status(),
        403
    );
}
