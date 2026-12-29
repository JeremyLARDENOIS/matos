#![allow(clippy::unwrap_used)]

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{
    Extension, Router,
    extract::Request,
    http::{StatusCode, header::CONTENT_TYPE},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use chrono::Utc;
use matos_auth::{AcceptedClients, FerrisKeyVerifier, Identity};
use matos_common::OrganizationId;
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug, domain::agent::SecretToken,
    infrastructure::postgres,
};
use matos_handlers::{AppState, Caller, idempotency::idempotency};
use serde_json::Value;
use sqlx::PgPool;
use tokio::{net::TcpListener, sync::Notify};
use uuid::Uuid;

const KEY: &str = "idempotency-key";
const SUBJECT: &str = "x-test-subject";

#[derive(Default)]
struct Probe {
    calls: AtomicUsize,
    failures: AtomicUsize,
    entered: Notify,
    release: Notify,
}

struct Fixture {
    probe: Arc<Probe>,
    base: String,
    client: reqwest::Client,
}

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

async fn organization(pool: &PgPool) -> Organization {
    let id = Uuid::now_v7();
    let slug = format!("test-{}", id.simple());
    let issuer_url = format!("http://idp.test/realms/{slug}");
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(&slug)
    .bind(&issuer_url)
    .execute(pool)
    .await
    .unwrap();
    Organization {
        id: OrganizationId(id),
        slug: OrganizationSlug::try_from(slug).unwrap(),
        name: "Test".into(),
        issuer_url,
        created_at: Utc::now(),
    }
}

fn caller(organization: &Organization, subject: &str) -> Caller {
    Caller {
        identity: Identity {
            subject: subject.to_owned(),
            issuer: organization.issuer_url.clone(),
            client_id: "matos-console".into(),
            username: None,
            email: None,
            display_name: None,
            actor: None,
            roles: vec![],
            scopes: vec![],
            expires_at: None,
        },
        organization: organization.clone(),
        token: SecretToken::new("user-token"),
    }
}

async fn count(Extension(probe): Extension<Arc<Probe>>, body: String) -> Response {
    let calls = probe.calls.fetch_add(1, Ordering::SeqCst) + 1;
    (
        StatusCode::CREATED,
        [(CONTENT_TYPE, "text/plain")],
        format!("call {calls}: {body}"),
    )
        .into_response()
}

async fn hold(Extension(probe): Extension<Arc<Probe>>) -> Response {
    probe.calls.fetch_add(1, Ordering::SeqCst);
    probe.entered.notify_one();
    probe.release.notified().await;
    StatusCode::ACCEPTED.into_response()
}

async fn stream(Extension(probe): Extension<Arc<Probe>>) -> Response {
    probe.calls.fetch_add(1, Ordering::SeqCst);
    (
        StatusCode::OK,
        [(CONTENT_TYPE, "text/event-stream")],
        "data: hello\n\n",
    )
        .into_response()
}

async fn fail(Extension(probe): Extension<Arc<Probe>>) -> Response {
    let failures = probe.failures.fetch_add(1, Ordering::SeqCst);
    probe.calls.fetch_add(1, Ordering::SeqCst);
    if failures == 0 {
        StatusCode::INTERNAL_SERVER_ERROR.into_response()
    } else {
        StatusCode::CREATED.into_response()
    }
}

async fn fixture() -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 4).await.unwrap();
    let organization = organization(&pool).await;
    let state = AppState {
        usecase: MatosUseCase::with_test_policies(pool),
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: None,
    };
    let probe = Arc::new(Probe::default());
    let app: Router = Router::new()
        .route("/count", post(count))
        .route("/hold", post(hold))
        .route("/fail", post(fail))
        .route("/stream", post(stream))
        .route("/read", get(count))
        .route_layer(middleware::from_fn_with_state(state.clone(), idempotency))
        .layer(middleware::from_fn(
            move |mut request: Request, next: Next| {
                let organization = organization.clone();
                async move {
                    let subject = request
                        .headers()
                        .get(SUBJECT)
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or("user-1")
                        .to_owned();
                    request
                        .extensions_mut()
                        .insert(caller(&organization, &subject));
                    next.run(request).await
                }
            },
        ))
        .layer(Extension(probe.clone()))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    Some(Fixture {
        probe,
        base: format!("http://{address}"),
        client: reqwest::Client::new(),
    })
}

impl Fixture {
    fn post(&self, path: &str, key: Option<&str>, body: &str) -> reqwest::RequestBuilder {
        let request = self
            .client
            .post(format!("{}{path}", self.base))
            .body(body.to_owned());
        match key {
            Some(key) => request.header(KEY, key),
            None => request,
        }
    }

    fn calls(&self) -> usize {
        self.probe.calls.load(Ordering::SeqCst)
    }
}

fn unique(label: &str) -> String {
    format!("{label}-{}", Uuid::now_v7().simple())
}

#[tokio::test]
async fn a_repeated_key_replays_the_first_response_without_a_second_effect() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let key = unique("replay");

    let first = fixture
        .post("/count", Some(&key), "hello")
        .send()
        .await
        .unwrap();
    let second = fixture
        .post("/count", Some(&key), "hello")
        .send()
        .await
        .unwrap();

    assert_eq!(first.status(), 201);
    assert!(first.headers().get("idempotent-replayed").is_none());
    assert_eq!(second.status(), 201);
    assert_eq!(second.headers()["idempotent-replayed"], "true");
    assert_eq!(second.headers()[CONTENT_TYPE], "text/plain");
    assert_eq!(first.text().await.unwrap(), "call 1: hello");
    assert_eq!(second.text().await.unwrap(), "call 1: hello");
    assert_eq!(fixture.calls(), 1);
}

#[tokio::test]
async fn the_same_key_with_another_body_is_refused_and_has_no_effect() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let key = unique("reused");
    fixture
        .post("/count", Some(&key), "a")
        .send()
        .await
        .unwrap();

    let response = fixture
        .post("/count", Some(&key), "b")
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 422);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "idempotency_key_reused");
    assert_eq!(body["status"], 422);
    assert_eq!(fixture.calls(), 1);
}

#[tokio::test]
async fn without_the_header_two_identical_requests_have_two_effects() {
    let Some(fixture) = fixture().await else {
        return;
    };

    fixture.post("/count", None, "a").send().await.unwrap();
    fixture.post("/count", None, "a").send().await.unwrap();
    let read = fixture
        .client
        .get(format!("{}/read", fixture.base))
        .header(KEY, unique("read"))
        .send()
        .await
        .unwrap();

    assert_eq!(read.status(), 201);
    assert_eq!(fixture.calls(), 3);
}

#[tokio::test]
async fn a_request_that_arrives_while_the_first_runs_gets_a_409() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let key = unique("busy");
    let first = tokio::spawn(fixture.post("/hold", Some(&key), "a").send());
    fixture.probe.entered.notified().await;

    let second = fixture.post("/hold", Some(&key), "a").send().await.unwrap();

    assert_eq!(second.status(), 409);
    let body: Value = second.json().await.unwrap();
    assert_eq!(body["code"], "idempotency_in_progress");
    fixture.probe.release.notify_one();
    assert_eq!(first.await.unwrap().unwrap().status(), 202);
    assert_eq!(fixture.calls(), 1);
}

#[tokio::test]
async fn a_replayed_event_stream_returns_its_status_without_running_again() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let key = unique("stream");

    let first = fixture
        .post("/stream", Some(&key), "a")
        .send()
        .await
        .unwrap();
    let first_status = first.status();
    let first_body = first.text().await.unwrap();
    let second = fixture
        .post("/stream", Some(&key), "a")
        .send()
        .await
        .unwrap();

    assert_eq!(first_status, 200);
    assert_eq!(first_body, "data: hello\n\n");
    assert_eq!(second.status(), 200);
    assert_eq!(second.headers()["idempotent-replayed"], "true");
    assert_eq!(second.headers()[CONTENT_TYPE], "text/event-stream");
    assert_eq!(second.text().await.unwrap(), "");
    assert_eq!(fixture.calls(), 1);
}

#[tokio::test]
async fn a_server_error_releases_the_key_and_the_handler_runs_again() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let key = unique("fail");

    let first = fixture.post("/fail", Some(&key), "a").send().await.unwrap();
    let second = fixture.post("/fail", Some(&key), "a").send().await.unwrap();
    let third = fixture.post("/fail", Some(&key), "a").send().await.unwrap();

    assert_eq!(first.status(), 500);
    assert_eq!(second.status(), 201);
    assert!(second.headers().get("idempotent-replayed").is_none());
    assert_eq!(third.status(), 201);
    assert_eq!(third.headers()["idempotent-replayed"], "true");
    assert_eq!(fixture.calls(), 2);
}

#[tokio::test]
async fn the_same_key_from_two_members_has_two_effects() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let key = unique("members");

    for subject in ["user-1", "user-2"] {
        let response = fixture
            .post("/count", Some(&key), "a")
            .header(SUBJECT, subject)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 201);
        assert!(response.headers().get("idempotent-replayed").is_none());
    }

    assert_eq!(fixture.calls(), 2);
}

#[tokio::test]
async fn an_invalid_key_is_a_400_and_the_handler_does_not_run() {
    let Some(fixture) = fixture().await else {
        return;
    };

    for key in ["", &"a".repeat(256), "a b"] {
        let response = fixture.post("/count", Some(key), "a").send().await.unwrap();
        assert_eq!(response.status(), 400, "key {key:?}");
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["code"], "invalid_idempotency_key");
    }
    let non_ascii = fixture
        .post("/count", None, "a")
        .header(KEY, "clé".as_bytes())
        .send()
        .await
        .unwrap();
    assert_eq!(non_ascii.status(), 400);
    assert_eq!(fixture.calls(), 0);
}

#[tokio::test]
async fn a_body_over_one_mebibyte_with_a_key_is_a_413() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let big = "x".repeat(1024 * 1024 + 1);

    let response = fixture
        .post("/count", Some(&unique("big")), &big)
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 413);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "idempotency_body_too_large");
    let without_key = fixture.post("/count", None, &big).send().await.unwrap();
    assert_eq!(without_key.status(), 201);
    assert_eq!(fixture.calls(), 1);
}
