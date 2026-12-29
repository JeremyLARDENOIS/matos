#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use matos_auth::{AcceptedClients, FerrisKeyVerifier};
use matos_core::{
    MatosUseCase,
    domain::{
        agent::SecretToken, authorization::Subject, execution::GithubAppCredentials,
        review_relaunch::signature::sign,
    },
    infrastructure::{crypto::SecretCipher, postgres},
};
use matos_github::{GithubApps, GithubBases};
use matos_handlers::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

const SECRET: &str = "webhook-secret";

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

async fn serve(secret: Option<&str>) -> Option<(String, PgPool)> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 2).await.unwrap();
    let usecase = MatosUseCase::with_test_policies(pool.clone())
        .with_secrets_cipher(SecretCipher::new(&[7; 32]).unwrap());
    let github = Arc::new(
        GithubApps::new(
            usecase.clone(),
            GithubBases {
                api_base: "http://127.0.0.1:1".into(),
                web_base: "http://127.0.0.1:1".into(),
            },
        )
        .unwrap(),
    );
    let state = AppState {
        usecase,
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: None,
    };
    let app =
        matos_handlers_cards::hooks_router(github, secret.map(SecretToken::new)).with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    Some((format!("http://{address}/api/v1/github/webhook"), pool))
}

async fn deliver(
    url: &str,
    event: &str,
    delivery: &str,
    body: &[u8],
    signature: Option<String>,
) -> (u16, Value) {
    deliver_from(url, None, event, delivery, body, signature).await
}

async fn deliver_from(
    url: &str,
    app_id: Option<i64>,
    event: &str,
    delivery: &str,
    body: &[u8],
    signature: Option<String>,
) -> (u16, Value) {
    let mut request = reqwest::Client::new()
        .post(url)
        .header("content-type", "application/json")
        .header("x-github-event", event)
        .header("x-github-delivery", delivery)
        .body(body.to_vec());
    if let Some(signature) = signature {
        request = request.header("x-hub-signature-256", signature);
    }
    if let Some(app_id) = app_id {
        request = request.header("x-github-hook-installation-target-id", app_id.to_string());
    }
    let response = request.send().await.unwrap();
    let status = response.status().as_u16();
    (status, response.json().await.unwrap_or(Value::Null))
}

async fn stored(pool: &PgPool, delivery: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM github_webhook_deliveries WHERE delivery_id = $1")
        .bind(delivery)
        .fetch_one(pool)
        .await
        .unwrap()
}

fn suite() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "action": "completed",
        "installation": {"id": 1},
        "repository": {"full_name": "acme/web"},
        "sender": {"login": "octocat", "type": "User"},
        "check_suite": {
            "head_sha": "abc123",
            "conclusion": "failure",
            "pull_requests": [{"number": 4, "head": {"ref": "x", "sha": "abc123"}}],
        },
    }))
    .unwrap()
}

#[tokio::test]
async fn a_bad_or_missing_signature_is_refused_before_anything_is_stored() {
    let Some((url, pool)) = serve(Some(SECRET)).await else {
        return;
    };
    let body = suite();
    let delivery = Uuid::now_v7().to_string();
    for signature in [
        None,
        Some(sign(b"another secret", &body)),
        Some("sha256=00".to_owned()),
    ] {
        let (status, error) = deliver(&url, "check_suite", &delivery, &body, signature).await;
        assert_eq!(status, 401);
        assert_eq!(error["code"], "unauthorized");
    }
    assert_eq!(stored(&pool, &delivery).await, 0);
}

#[tokio::test]
async fn a_new_delivery_is_processed_and_a_repeated_one_ignored() {
    let Some((url, pool)) = serve(Some(SECRET)).await else {
        return;
    };
    let body = suite();
    let delivery = Uuid::now_v7().to_string();
    let signature = sign(SECRET.as_bytes(), &body);

    let (status, first) = deliver(
        &url,
        "check_suite",
        &delivery,
        &body,
        Some(signature.clone()),
    )
    .await;
    assert_eq!(status, 202);
    assert_eq!(first["outcome"], "ignored");
    assert_eq!(stored(&pool, &delivery).await, 1);

    let (status, again) = deliver(&url, "check_suite", &delivery, &body, Some(signature)).await;
    assert_eq!(status, 200);
    assert_eq!(again["outcome"], "duplicate");
    assert_eq!(stored(&pool, &delivery).await, 1);
}

#[tokio::test]
async fn an_unknown_event_is_accepted_and_does_nothing() {
    let Some((url, _)) = serve(Some(SECRET)).await else {
        return;
    };
    let body = br#"{"zen":"Keep it logically awesome."}"#;
    let (status, outcome) = deliver(
        &url,
        "ping",
        &Uuid::now_v7().to_string(),
        body,
        Some(sign(SECRET.as_bytes(), body)),
    )
    .await;
    assert_eq!(status, 202);
    assert_eq!(outcome["outcome"], "ignored");
}

#[tokio::test]
async fn without_a_secret_the_hook_does_not_exist() {
    let Some((url, _)) = serve(None).await else {
        return;
    };
    let body = suite();
    let (status, _) = deliver(
        &url,
        "check_suite",
        &Uuid::now_v7().to_string(),
        &body,
        Some(sign(SECRET.as_bytes(), &body)),
    )
    .await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn a_body_over_one_mebibyte_is_refused() {
    let Some((url, _)) = serve(Some(SECRET)).await else {
        return;
    };
    let body = vec![b' '; 1024 * 1024 + 1];
    let (status, _) = deliver(
        &url,
        "check_suite",
        &Uuid::now_v7().to_string(),
        &body,
        Some(sign(SECRET.as_bytes(), &body)),
    )
    .await;
    assert_eq!(status, 413);
}

/// An App created with its webhook: GitHub signs with the secret it gave it.
async fn app_with_webhook_secret(pool: &PgPool, secret: &str) -> i64 {
    let organization_id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(organization_id)
    .bind(format!("test-{}", organization_id.simple()))
    .bind(format!("http://idp.test/realms/{organization_id}"))
    .execute(pool)
    .await
    .unwrap();
    let organization_id = matos_common::OrganizationId(organization_id);
    let app_id = (Uuid::now_v7().as_u128() & 0x3FFF_FFFF_FFFF_FFFF) as i64;
    MatosUseCase::with_test_policies(pool.clone())
        .with_secrets_cipher(SecretCipher::new(&[7; 32]).unwrap())
        .save_github_app(
            Subject {
                id: "admin".into(),
                organization_id,
                actor: None,
                is_admin: true,
            },
            GithubAppCredentials {
                organization_id,
                app_id,
                slug: "matos-acme".into(),
                client_id: "Iv1.client".into(),
                client_secret: SecretToken::new("client-secret"),
                private_key_pem: SecretToken::new("pem"),
                webhook_secret: SecretToken::new(secret),
                html_url: "https://github.com/apps/matos-acme".into(),
                owner_login: "acme".into(),
                owner_type: "Organization".into(),
                created_by: "admin".into(),
                created_at: chrono::Utc::now(),
            },
        )
        .await
        .unwrap();
    app_id
}

#[tokio::test]
async fn an_app_signs_with_its_own_secret_without_a_global_one() {
    let Some((url, pool)) = serve(None).await else {
        return;
    };
    let app_id = app_with_webhook_secret(&pool, "the-app-secret").await;
    let body = suite();

    let (status, _) = deliver_from(
        &url,
        Some(app_id),
        "check_suite",
        &Uuid::now_v7().to_string(),
        &body,
        Some(sign(b"the-app-secret", &body)),
    )
    .await;
    assert_eq!(status, 202);

    let delivery = Uuid::now_v7().to_string();
    let (status, _) = deliver_from(
        &url,
        Some(app_id),
        "check_suite",
        &delivery,
        &body,
        Some(sign(SECRET.as_bytes(), &body)),
    )
    .await;
    assert_eq!(status, 401);
    assert_eq!(stored(&pool, &delivery).await, 0);
}

#[tokio::test]
async fn the_global_secret_still_signs_for_an_app_that_has_its_own() {
    let Some((url, pool)) = serve(Some(SECRET)).await else {
        return;
    };
    let app_id = app_with_webhook_secret(&pool, "the-app-secret").await;
    let body = suite();
    let (status, _) = deliver_from(
        &url,
        Some(app_id),
        "check_suite",
        &Uuid::now_v7().to_string(),
        &body,
        Some(sign(SECRET.as_bytes(), &body)),
    )
    .await;
    assert_eq!(status, 202);
}

#[tokio::test]
async fn an_issue_comment_or_pull_request_event_is_queued_for_the_routines() {
    let Some((url, pool)) = serve(Some(SECRET)).await else {
        return;
    };
    let body = serde_json::to_vec(&json!({
        "action": "opened",
        "installation": {"id": 99},
        "repository": {"full_name": "acme/api"},
        "sender": {"login": "alice", "type": "User"},
        "pull_request": {"number": 1},
    }))
    .unwrap();
    let delivery = Uuid::now_v7().to_string();
    let signature = Some(sign(SECRET.as_bytes(), &body));

    let (status, outcome) =
        deliver(&url, "pull_request", &delivery, &body, signature.clone()).await;
    assert_eq!(status, 202);
    assert_eq!(outcome["outcome"], "queued");
    let (status, _) = deliver(&url, "pull_request", &delivery, &body, signature).await;
    assert_eq!(status, 200, "a redelivery is not queued twice");

    let (event, installation, pending): (String, i64, String) = sqlx::query_as(
        "SELECT event, installation_id, status FROM github_routine_events WHERE delivery_id = $1",
    )
    .bind(&delivery)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (event.as_str(), installation, pending.as_str()),
        ("pull_request", 99, "pending")
    );
}
