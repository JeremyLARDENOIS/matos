#![allow(clippy::unwrap_used)]

use axum::Router;
use matos_auth::{AcceptedClients, FerrisKeyVerifier};
use matos_core::MatosUseCase;
use matos_handlers::{
    AppState,
    auth_config::{self, AuthConfig},
};
use reqwest::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

async fn organization(pool: &PgPool, slug: &str, issuer_url: &str) {
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(Uuid::now_v7())
    .bind(slug)
    .bind(issuer_url)
    .execute(pool)
    .await
    .unwrap();
}

async fn serve(pool: &PgPool) -> String {
    let state = AppState {
        usecase: MatosUseCase::with_test_policies(pool.clone()),
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-cli"])),
        delegation: None,
    };
    let app: Router = auth_config::router(AuthConfig {
        client_id: "matos-cli".into(),
        resource: "http://api.test".into(),
    })
    .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

#[tokio::test]
async fn the_config_lists_the_issuers_without_authentication() {
    let Some(url) = database_url() else { return };
    let pool = PgPool::connect(&url).await.unwrap();
    let id = Uuid::now_v7().simple().to_string();
    let issuer = format!("http://idp.test/realms/{id}");
    organization(&pool, &format!("test-{id}"), &issuer).await;
    let base = serve(&pool).await;

    let response = reqwest::get(format!("{base}/api/v1/auth/config"))
        .await
        .unwrap();
    let body: Value = response.json().await.unwrap();

    assert_eq!(body["client_id"], "matos-cli");
    assert_eq!(body["resource"], "http://api.test");
    let issuers = body["issuers"].as_array().unwrap();
    assert!(issuers.contains(&json!(issuer)));
    let mut sorted = issuers.clone();
    sorted.sort_by_key(|issuer| issuer.as_str().unwrap().to_owned());
    assert_eq!(*issuers, sorted);
    assert!(!body.to_string().contains(&format!("test-{id}")));
}

#[tokio::test]
async fn an_organization_narrows_the_issuers_and_an_unknown_one_is_not_found() {
    let Some(url) = database_url() else { return };
    let pool = PgPool::connect(&url).await.unwrap();
    let id = Uuid::now_v7().simple().to_string();
    let slug = format!("test-{id}");
    let issuer = format!("http://idp.test/realms/{id}");
    organization(&pool, &slug, &issuer).await;
    let base = serve(&pool).await;

    let found: Value = reqwest::get(format!("{base}/api/v1/auth/config?organization={slug}"))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let unknown = reqwest::get(format!("{base}/api/v1/auth/config?organization=nope-{id}"))
        .await
        .unwrap();

    assert_eq!(found["issuers"], json!([issuer]));
    assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
}
