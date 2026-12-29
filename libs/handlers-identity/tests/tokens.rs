#![allow(clippy::unwrap_used)]

use axum::{Extension, Router, middleware};
use chrono::Utc;
use matos_auth::{AcceptedClients, FerrisKeyVerifier, Identity};
use matos_common::OrganizationId;
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{agent::SecretToken, api_token::service::CreateApiToken, authorization::Subject},
    infrastructure::postgres,
};
use matos_handlers::{AppState, Caller, auth::authenticate};
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use uuid::Uuid;

struct Fixture {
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
    let state = AppState {
        usecase: MatosUseCase::with_test_policies(pool),
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: None,
    };
    Some(Fixture {
        organization,
        state,
    })
}

async fn listen(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

impl Fixture {
    async fn signed_in(&self, subject: &str) -> String {
        let caller = Caller {
            identity: Identity {
                subject: subject.into(),
                issuer: self.organization.issuer_url.clone(),
                client_id: "matos-console".into(),
                username: None,
                email: None,
                display_name: None,
                actor: None,
                roles: vec![],
                scopes: vec![],
                expires_at: None,
            },
            organization: self.organization.clone(),
            token: SecretToken::new("user-token"),
        };
        listen(
            matos_handlers_identity::router()
                .layer(Extension(caller))
                .with_state(self.state.clone()),
        )
        .await
    }

    async fn authenticated(&self) -> String {
        listen(
            matos_handlers_identity::router()
                .route_layer(middleware::from_fn_with_state(
                    self.state.clone(),
                    authenticate,
                ))
                .with_state(self.state.clone()),
        )
        .await
    }

    async fn token(&self, subject: &str, scopes: &[&str]) -> String {
        self.state
            .usecase
            .create_api_token(
                Subject {
                    id: subject.into(),
                    organization_id: self.organization.id,
                    actor: None,
                    is_admin: false,
                },
                CreateApiToken {
                    name: "ci".into(),
                    scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
                    expires_in: None,
                },
            )
            .await
            .unwrap()
            .secret
            .expose()
            .to_owned()
    }
}

#[tokio::test]
async fn a_signed_in_member_creates_a_token_shown_once_then_lists_it_without_secret() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let base = fixture.signed_in("alice").await;
    let client = reqwest::Client::new();

    let created = client
        .post(format!("{base}/api/v1/tokens"))
        .json(&json!({"name": "github-actions", "scopes": ["matos:read"], "expires_in": 31536000}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let created: Value = created.json().await.unwrap();
    assert!(created["token"].as_str().unwrap().starts_with("mat_"));
    assert_eq!(created["scopes"], json!(["matos:read"]));
    assert_eq!(created["name"], "github-actions");

    let listed: Value = client
        .get(format!("{base}/api/v1/tokens"))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], created["id"]);
    assert!(items[0].get("token").is_none());

    let revoked = client
        .delete(format!(
            "{base}/api/v1/tokens/{}",
            created["id"].as_str().unwrap()
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(revoked.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn invalid_scopes_are_refused() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let base = fixture.signed_in("alice").await;
    let response = reqwest::Client::new()
        .post(format!("{base}/api/v1/tokens"))
        .json(&json!({"name": "ci", "scopes": ["matos:admin"]}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
}

#[tokio::test]
async fn an_api_token_authenticates_as_its_member() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let token = fixture.token("alice", &["matos:read"]).await;
    let base = fixture.authenticated().await;

    let response = reqwest::Client::new()
        .get(format!("{base}/api/v1/tokens"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let listed: Value = response.json().await.unwrap();
    assert_eq!(listed["items"][0]["member_subject"], "alice");
}

#[tokio::test]
async fn a_read_token_cannot_write_and_no_token_manages_tokens() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let read = fixture.token("alice", &["matos:read"]).await;
    let write = fixture.token("alice", &["matos:read", "matos:write"]).await;
    let base = fixture.authenticated().await;
    let client = reqwest::Client::new();
    let body = json!({"name": "again", "scopes": ["matos:read"]});

    for token in [&read, &write] {
        let response = client
            .post(format!("{base}/api/v1/tokens"))
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }
    let response = client
        .delete(format!("{base}/api/v1/tokens/{}", Uuid::now_v7()))
        .bearer_auth(&write)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_unknown_api_token_is_unauthorized() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let base = fixture.authenticated().await;
    let response = reqwest::Client::new()
        .get(format!("{base}/api/v1/tokens"))
        .bearer_auth("mat_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
