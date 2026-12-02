//! An API running without sign-in (`AUTH_PROVIDER=none`) and without a policy
//! decision point (`AUTHZ_ENGINE=allow-all`): every request is the local user's,
//! it goes through, and its decision is still audited.

#![allow(clippy::unwrap_used)]

use axum::{Router, middleware};
use matos_auth::{AcceptedClients, FerrisKeyVerifier};
use matos_core::{LOCAL_ISSUER, MatosUseCase, infrastructure::postgres};
use matos_handlers::{
    AppState,
    auth::{LOCAL_SUBJECT, LocalUser, authenticate_locally},
};
use serde_json::Value;
use tokio::net::TcpListener;

async fn usecase() -> Option<(sqlx::PgPool, MatosUseCase)> {
    let url = match std::env::var("DATABASE_URL") {
        Ok(url) => url,
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => return None,
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    Some((pool.clone(), MatosUseCase::allowing_everything(pool)))
}

#[tokio::test]
async fn the_local_organization_is_created_once() {
    let Some((_, usecase)) = usecase().await else {
        return;
    };

    let first = usecase.ensure_local_organization().await.unwrap();
    let second = usecase.ensure_local_organization().await.unwrap();

    assert_eq!(first.id, second.id);
    assert_eq!(first.issuer_url, LOCAL_ISSUER);
    assert_eq!(first.slug.as_str(), "local");
}

#[tokio::test]
async fn without_sign_in_a_request_without_token_is_the_local_users_and_is_audited() {
    let Some((pool, usecase)) = usecase().await else {
        return;
    };
    let organization = usecase.ensure_local_organization().await.unwrap();
    let state = AppState {
        usecase,
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: None,
    };
    let app: Router = matos_handlers_identity::router()
        .route_layer(middleware::from_fn_with_state(
            LocalUser::new(organization.clone()),
            authenticate_locally,
        ))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });

    let me = reqwest::get(format!("{base}/api/v1/me")).await.unwrap();
    assert_eq!(me.status(), 200);
    let me: Value = me.json().await.unwrap();
    assert_eq!(me["subject"], LOCAL_SUBJECT);
    assert_eq!(me["organization"]["slug"], "local");

    let before: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 AND subject = $2 AND allowed",
    )
    .bind(organization.id.0)
    .bind(LOCAL_SUBJECT)
    .fetch_one(&pool)
    .await
    .unwrap();
    let members = reqwest::get(format!("{base}/api/v1/members"))
        .await
        .unwrap();
    assert_eq!(members.status(), 200);
    let after: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 AND subject = $2 AND allowed",
    )
    .bind(organization.id.0)
    .bind(LOCAL_SUBJECT)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(after > before, "the allowed decision is audited");
}
