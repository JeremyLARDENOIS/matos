#![allow(clippy::unwrap_used)]

use axum::{Router, middleware, routing::get};
use matos_handlers::version::{self, VERSION_HEADER};
use serde_json::{Value, json};
use tokio::net::TcpListener;

const VERSION: &str = "9.9.9";

async fn serve() -> String {
    let app = Router::new()
        .merge(version::router::<()>(VERSION))
        .route("/other", get(|| async { "ok" }))
        .layer(middleware::from_fn_with_state(
            VERSION,
            version::version_header,
        ));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

#[tokio::test]
async fn the_version_route_needs_no_token() {
    let base = serve().await;
    let response = reqwest::get(format!("{base}/api/v1/version"))
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body, json!({"version": VERSION}));
}

#[tokio::test]
async fn every_response_carries_the_version_header() {
    let base = serve().await;
    for path in ["/other", "/api/v1/version", "/missing"] {
        let response = reqwest::get(format!("{base}{path}")).await.unwrap();
        assert_eq!(response.headers()[VERSION_HEADER.as_str()], VERSION);
    }
}
