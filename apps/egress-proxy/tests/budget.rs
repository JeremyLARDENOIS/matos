#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::{
    convert::Infallible,
    str::FromStr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::{Body, Bytes},
    extract::State,
    http::StatusCode,
    response::Response,
    routing::any,
};
use chrono::Utc;
use futures_util::stream;
use matos_common::{OrganizationId, ProviderKeyId, RunId};
use matos_core::{
    MatosUseCase,
    domain::{
        agent::SecretToken,
        budget::BudgetReservation,
        execution::{ExecutionMode, RepositoryRef, TaskGrant},
        github_user::GitIdentity,
        provider::ProviderKind,
        run::step::Pricing,
    },
};
use matos_egress_proxy::{
    Credentials, CredentialsError, Proxy, ProxyConfig, RegistryConfig, router,
};
use sqlx::{
    Connection, PgConnection, PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};
use tokio::{net::TcpListener, sync::Notify};
use uuid::Uuid;

const ROLE_SQL: &str = include_str!("../../../deploy/postgres/egress-proxy-role.sql");
const ROLE: &str = "matos_egress_proxy";
const PASSWORD: &str = "proxy-budget-test";
const TOKEN: &str = "task-token-budget";
const MODEL: &str = "claude-sonnet-5-5";
const BODY: &str = r#"{"model":"claude-sonnet-5-5","max_tokens":1024,"messages":[]}"#;
const CODEX_MODEL: &str = "gpt-6-luna";
const AGY_MODEL: &str = "gemini-3.1-pro";
const AGY_WIRE: &str = "gemini-3.1-pro-preview";
const VIBE_MODEL: &str = "mistral-large-4-0";
const AGY_BODY: &str = include_str!("fixtures/agy-request-body.json");
const VIBE_BODY: &str = include_str!("fixtures/vibe-request-body.json");

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

fn sha256(token: &str) -> [u8; 32] {
    use aws_lc_rs::digest;
    let mut out = [0u8; 32];
    out.copy_from_slice(digest::digest(&digest::SHA256, token.as_bytes()).as_ref());
    out
}

struct Database {
    grant: TaskGrant,
    usecase: MatosUseCase,
}

impl Credentials for Database {
    async fn grant(&self, token_sha256: [u8; 32]) -> Result<Option<TaskGrant>, CredentialsError> {
        Ok((token_sha256 == sha256(TOKEN)).then(|| self.grant.clone()))
    }

    async fn executor_keys(
        &self,
        _: ProviderKind,
        _: &TaskGrant,
    ) -> Result<Vec<(ProviderKeyId, SecretToken)>, CredentialsError> {
        Ok(vec![(
            ProviderKeyId(Uuid::now_v7()),
            SecretToken::new("sk-ant-real"),
        )])
    }

    async fn pause_key(
        &self,
        _: OrganizationId,
        _: ProviderKeyId,
        _: chrono::DateTime<Utc>,
    ) -> Result<(), CredentialsError> {
        Ok(())
    }

    async fn record_key(
        &self,
        _: RunId,
        _: OrganizationId,
        _: ProviderKeyId,
    ) -> Result<(), CredentialsError> {
        Ok(())
    }

    async fn github_token(
        &self,
        _: OrganizationId,
        _: &RepositoryRef,
        _: ExecutionMode,
    ) -> Result<Option<SecretToken>, CredentialsError> {
        Ok(None)
    }

    async fn member_github_token(
        &self,
        _: OrganizationId,
        _: &str,
    ) -> Result<Option<SecretToken>, CredentialsError> {
        Ok(None)
    }

    async fn reserve(
        &self,
        run_id: RunId,
        organization_id: OrganizationId,
        estimate_micros: i64,
    ) -> Result<BudgetReservation, CredentialsError> {
        self.usecase
            .hold_for_run(run_id, organization_id, estimate_micros)
            .await
            .map_err(|error| CredentialsError(error.to_string()))
    }

    async fn model_prices(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Vec<(ProviderKind, String, Pricing)>, CredentialsError> {
        self.usecase
            .stored_model_prices(organization_id)
            .await
            .map_err(|error| CredentialsError(error.to_string()))
    }

    async fn settle(
        &self,
        reservation: BudgetReservation,
        actual_micros: i64,
    ) -> Result<(), CredentialsError> {
        self.usecase
            .settle_reservation(reservation.id, actual_micros)
            .await
            .map(|_| ())
            .map_err(|error| CredentialsError(error.to_string()))
    }
}

struct World {
    owner: PgPool,
    usecase: MatosUseCase,
    proxy_url: String,
    upstream_hits: Arc<AtomicUsize>,
    run_id: RunId,
}

async fn count(State(hits): State<Arc<AtomicUsize>>) -> StatusCode {
    hits.fetch_add(1, Ordering::SeqCst);
    StatusCode::OK
}

async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}")
}

async fn world(limit_cents: i64) -> Option<World> {
    let upstream_hits = Arc::new(AtomicUsize::new(0));
    let upstream = Router::new()
        .fallback(any(count))
        .with_state(upstream_hits.clone());
    world_with(limit_cents, MODEL, upstream, upstream_hits).await
}

async fn world_with(
    limit_cents: i64,
    model: &str,
    upstream: Router,
    upstream_hits: Arc<AtomicUsize>,
) -> Option<World> {
    let url = database_url().or_else(|| {
        eprintln!("skipped: DATABASE_URL is unset");
        None
    })?;
    let owner = PgPool::connect(&url).await.unwrap();
    let mut setup = PgConnection::connect(&url).await.unwrap();
    sqlx::query("SELECT pg_advisory_lock(hashtext($1))")
        .bind(ROLE)
        .execute(&mut setup)
        .await
        .unwrap();
    sqlx::raw_sql(ROLE_SQL).execute(&mut setup).await.unwrap();
    sqlx::query(&format!("ALTER ROLE {ROLE} PASSWORD '{PASSWORD}'"))
        .execute(&mut setup)
        .await
        .unwrap();
    setup.close().await.unwrap();
    let options = PgConnectOptions::from_str(&url)
        .unwrap()
        .username(ROLE)
        .password(PASSWORD);
    let proxy_pool = PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .unwrap();

    let organization = Uuid::now_v7();
    let transcript = Uuid::now_v7();
    let run_id = RunId::new();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(organization)
    .bind(format!("test-{}", organization.simple()))
    .bind(format!("http://idp.test/realms/{organization}"))
    .execute(&owner)
    .await
    .unwrap();
    sqlx::query("INSERT INTO transcripts (id, organization_id, submitted_by, title, body, created_at) VALUES ($1, $2, 'u', 't', 'b', now())")
        .bind(transcript)
        .bind(organization)
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO runs (id, organization_id, transcript_id, initiated_by, status, pipeline, created_at, started_at) VALUES ($1, $2, $3, 'u', 'running', '{extract}', now(), now())")
        .bind(run_id.0)
        .bind(organization)
        .bind(transcript)
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query("INSERT INTO budgets (id, organization_id, monthly_limit_cents, updated_by, updated_at) VALUES ($1, $2, $3, 'admin', now())")
        .bind(Uuid::now_v7())
        .bind(organization)
        .bind(limit_cents)
        .execute(&owner)
        .await
        .unwrap();

    let upstream = serve(upstream).await;
    let grant = TaskGrant {
        run_id,
        organization_id: OrganizationId(organization),
        repository: "acme/web".parse().unwrap(),
        branch: "matos/x".into(),
        model: model.into(),
        mode: ExecutionMode::Change,
        companions: Vec::new(),
        writable_repositories: Vec::new(),
        attachment_paths: Vec::new(),
        initiated_by: None,
        provider_keys: Vec::new(),
        git_identity: GitIdentity::App,
        expires_at: Utc::now() + chrono::Duration::minutes(30),
        revoked_at: None,
    };
    let unused = "http://127.0.0.1:1".to_owned();
    let proxy = Proxy::with_http(
        Database {
            grant,
            usecase: MatosUseCase::with_test_policies(proxy_pool),
        },
        ProxyConfig {
            anthropic_base: upstream.clone(),
            openai_base: upstream.clone(),
            google_base: upstream.clone(),
            mistral_base: upstream,
            github_base: unused.clone(),
            registries: RegistryConfig {
                crates_index_base: unused.clone(),
                crates_static_base: unused.clone(),
                npm_base: unused.clone(),
                rustup_base: unused,
                public_base: None,
            },
            attachments_base: None,
            api_base: None,
        },
        reqwest::Client::builder().no_proxy().build().unwrap(),
    );
    Some(World {
        usecase: MatosUseCase::with_test_policies(owner.clone()),
        owner,
        proxy_url: serve(router(proxy)).await,
        upstream_hits,
        run_id,
    })
}

impl World {
    async fn call(&self) -> reqwest::Response {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(format!("{}/anthropic/v1/messages", self.proxy_url))
            .header("x-api-key", TOKEN)
            .header("content-type", "application/json")
            .body(BODY)
            .send()
            .await
            .unwrap()
    }

    async fn reservations(&self, status: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM budget_reservations WHERE run_id = $1 AND status = $2",
        )
        .bind(self.run_id.0)
        .bind(status)
        .fetch_one(&self.owner)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn spec_budget_7_the_proxy_answers_402_without_an_upstream_call_and_the_run_ends_paused() {
    let Some(world) = world(1).await else { return };

    let response = world.call().await;

    assert_eq!(response.status(), 402);
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(body["type"], "error");
    assert_eq!(body["error"]["type"], "budget_exceeded");
    assert_eq!(world.upstream_hits.load(Ordering::SeqCst), 0);
    assert_eq!(world.reservations("refused").await, 1);

    assert!(
        world
            .usecase
            .pause_run_if_refused(world.run_id)
            .await
            .unwrap()
    );
    let (status, reason): (String, Option<String>) =
        sqlx::query_as("SELECT status, paused_reason FROM runs WHERE id = $1")
            .bind(world.run_id.0)
            .fetch_one(&world.owner)
            .await
            .unwrap();
    assert_eq!(status, "paused");
    assert_eq!(reason.as_deref(), Some("budget"));
}

#[tokio::test]
async fn a_call_with_room_is_relayed_and_leaves_a_reserved_row() {
    let Some(world) = world(100_000).await else {
        return;
    };

    let response = world.call().await;

    assert_eq!(response.status(), 200);
    assert_eq!(world.upstream_hits.load(Ordering::SeqCst), 1);
    assert_eq!(world.reservations("reserved").await, 1);
    assert_eq!(world.reservations("refused").await, 0);
}

const FIRST_EVENT: &str = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":1000,\"output_tokens\":1}}}\n\n";
const LAST_EVENTS: &str = "event: message_delta\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":200}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";

fn price_cost(kind: ProviderKind, model: &str, input: u64, output: u64) -> i64 {
    let pricing = matos_runtime_rig::price_book()
        .price_of(kind, model)
        .pricing;
    i64::try_from(
        (u128::from(input) * u128::from(pricing.input_per_million_micros)
            + u128::from(output) * u128::from(pricing.output_per_million_micros))
            / 1_000_000,
    )
    .unwrap()
}

fn canned(content_type: &'static str, body: &'static str) -> Router {
    Router::new().fallback(any(move || async move {
        Response::builder()
            .status(StatusCode::OK)
            .header("content-type", content_type)
            .body(Body::from(body))
            .unwrap()
    }))
}

async fn gated(State(gate): State<Arc<Notify>>) -> Response {
    let pieces = [FIRST_EVENT, LAST_EVENTS];
    let body = stream::unfold((0usize, gate), move |(index, gate)| async move {
        let piece = pieces.get(index)?;
        if index == 1 {
            tokio::time::timeout(Duration::from_secs(5), gate.notified())
                .await
                .ok()?;
        }
        Some((Ok::<_, Infallible>(Bytes::from(*piece)), (index + 1, gate)))
    });
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/event-stream")
        .body(Body::from_stream(body))
        .unwrap()
}

impl World {
    async fn post(&self, path: &str, auth: (&str, String), body: &str) -> reqwest::Response {
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .post(format!("{}{path}", self.proxy_url))
            .header(auth.0, auth.1)
            .header("content-type", "application/json")
            .body(body.to_owned())
            .send()
            .await
            .unwrap()
    }

    async fn reservation(&self) -> (String, i64, Option<i64>) {
        sqlx::query_as(
            "SELECT status, estimate_micros, actual_micros FROM budget_reservations WHERE run_id = $1",
        )
        .bind(self.run_id.0)
        .fetch_one(&self.owner)
        .await
        .unwrap()
    }

    async fn settled(&self) -> (String, i64, Option<i64>) {
        for _ in 0..100 {
            let row = self.reservation().await;
            if row.2.is_some() {
                return row;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        self.reservation().await
    }

    async fn unsettled(&self) -> (String, i64, Option<i64>) {
        tokio::time::sleep(Duration::from_millis(400)).await;
        self.reservation().await
    }

    async fn spent(&self) -> i64 {
        sqlx::query_scalar("SELECT budget_spend($1, NULL, now())")
            .bind(
                sqlx::query_scalar::<_, Uuid>("SELECT organization_id FROM runs WHERE id = $1")
                    .bind(self.run_id.0)
                    .fetch_one(&self.owner)
                    .await
                    .unwrap(),
            )
            .fetch_one(&self.owner)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn spec_117_an_anthropic_answer_with_usage_settles_the_reservation_at_the_real_cost() {
    let body = r#"{"id":"m","usage":{"input_tokens":1000,"output_tokens":200}}"#;
    let hits = Arc::new(AtomicUsize::new(0));
    let Some(world) = world_with(100_000, MODEL, canned("application/json", body), hits).await
    else {
        return;
    };

    let response = world.call().await;

    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.unwrap(), body);
    let (status, estimate, actual) = world.settled().await;
    let cost = price_cost(ProviderKind::Anthropic, MODEL, 1000, 200);
    assert_eq!(status, "reserved");
    assert_eq!(actual, Some(cost));
    assert!(cost < estimate, "the estimate was dearer than the call");
    assert_eq!(world.spent().await, cost);
}

#[tokio::test]
async fn spec_117_an_anthropic_stream_flows_unbuffered_and_settles_when_it_ends() {
    let gate = Arc::new(Notify::new());
    let upstream = Router::new().fallback(any(gated)).with_state(gate.clone());
    let hits = Arc::new(AtomicUsize::new(0));
    let Some(world) = world_with(100_000, MODEL, upstream, hits).await else {
        return;
    };

    let mut response = world.call().await;
    let first = response.chunk().await.unwrap().unwrap();

    assert_eq!(first, FIRST_EVENT.as_bytes());
    let (_, _, before) = world.reservation().await;
    assert_eq!(before, None, "nothing settles before the stream ends");
    gate.notify_one();
    let mut rest = Vec::new();
    while let Some(chunk) = response.chunk().await.unwrap() {
        rest.extend_from_slice(&chunk);
    }
    assert_eq!(rest, LAST_EVENTS.as_bytes());
    let (_, _, actual) = world.settled().await;
    assert_eq!(
        actual,
        Some(price_cost(ProviderKind::Anthropic, MODEL, 1000, 200))
    );
}

#[tokio::test]
async fn spec_117_an_openai_stream_with_usage_settles_the_reservation() {
    let stream = "event: response.output_text.delta\ndata: {\"type\":\"response.output_text.delta\",\"delta\":\"x\"}\n\nevent: response.completed\ndata: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":4000,\"output_tokens\":900}}}\n\n";
    let hits = Arc::new(AtomicUsize::new(0));
    let Some(world) = world_with(
        100_000,
        CODEX_MODEL,
        canned("text/event-stream", stream),
        hits,
    )
    .await
    else {
        return;
    };

    let response = world
        .post(
            "/openai/v1/responses",
            ("authorization", format!("Bearer {TOKEN}")),
            &serde_json::json!({"model": CODEX_MODEL, "store": false, "input": []}).to_string(),
        )
        .await;

    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.unwrap(), stream);
    let (_, _, actual) = world.settled().await;
    assert_eq!(
        actual,
        Some(price_cost(ProviderKind::OpenAi, CODEX_MODEL, 4000, 900))
    );
}

#[tokio::test]
async fn spec_117_a_google_answer_with_usage_metadata_settles_the_reservation() {
    let body = r#"{"candidates":[],"usageMetadata":{"promptTokenCount":2500,"candidatesTokenCount":300,"thoughtsTokenCount":100}}"#;
    let hits = Arc::new(AtomicUsize::new(0));
    let Some(world) = world_with(100_000, AGY_MODEL, canned("application/json", body), hits).await
    else {
        return;
    };

    let response = world
        .post(
            &format!("/google/v1beta/models/{AGY_WIRE}:generateContent"),
            ("x-goog-api-key", TOKEN.to_owned()),
            AGY_BODY,
        )
        .await;

    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.unwrap(), body);
    let (_, _, actual) = world.settled().await;
    assert_eq!(
        actual,
        Some(price_cost(ProviderKind::Google, AGY_MODEL, 2500, 400))
    );
}

#[tokio::test]
async fn spec_117_a_mistral_stream_with_usage_settles_the_reservation() {
    let stream = "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}],\"usage\":null}\n\ndata: {\"choices\":[],\"usage\":{\"prompt_tokens\":1200,\"completion_tokens\":340}}\n\ndata: [DONE]\n\n";
    let hits = Arc::new(AtomicUsize::new(0));
    let Some(world) = world_with(
        100_000,
        VIBE_MODEL,
        canned("text/event-stream", stream),
        hits,
    )
    .await
    else {
        return;
    };

    let response = world
        .post(
            "/mistral/v1/chat/completions",
            ("authorization", format!("Bearer {TOKEN}")),
            VIBE_BODY,
        )
        .await;

    assert_eq!(response.status(), 200);
    assert_eq!(response.text().await.unwrap(), stream);
    let (_, _, actual) = world.settled().await;
    assert_eq!(
        actual,
        Some(price_cost(ProviderKind::Mistral, VIBE_MODEL, 1200, 340))
    );
}

#[tokio::test]
async fn spec_117_an_answer_without_usage_keeps_the_estimate_held() {
    for (content_type, body) in [
        ("application/json", r#"{"id":"m"}"#),
        ("text/event-stream", "event: ping\ndata: {}\n\n"),
        ("application/json", "not json at all"),
    ] {
        let hits = Arc::new(AtomicUsize::new(0));
        let Some(world) = world_with(100_000, MODEL, canned(content_type, body), hits).await else {
            return;
        };

        let response = world.call().await;

        assert_eq!(response.status(), 200);
        assert_eq!(response.text().await.unwrap(), body);
        let (status, estimate, actual) = world.unsettled().await;
        assert_eq!((status.as_str(), actual), ("reserved", None), "{body}");
        assert_eq!(world.spent().await, estimate);
    }
}

#[tokio::test]
async fn spec_117_a_failed_answer_keeps_the_estimate_held() {
    let upstream = Router::new().fallback(any(|| async {
        Response::builder()
            .status(StatusCode::TOO_MANY_REQUESTS)
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"usage":{"input_tokens":1,"output_tokens":1}}"#,
            ))
            .unwrap()
    }));
    let hits = Arc::new(AtomicUsize::new(0));
    let Some(world) = world_with(100_000, MODEL, upstream, hits).await else {
        return;
    };

    let response = world.call().await;

    assert_eq!(response.status(), 429);
    let (status, _, actual) = world.unsettled().await;
    assert_eq!((status.as_str(), actual), ("reserved", None));
}

#[tokio::test]
async fn spec_117_a_stream_cut_short_settles_nothing() {
    let upstream = Router::new().fallback(any(|| async {
        let body = stream::iter([
            Ok::<_, std::io::Error>(Bytes::from(FIRST_EVENT)),
            Err(std::io::Error::other("the upstream dropped")),
        ]);
        Response::builder()
            .status(StatusCode::OK)
            .header("content-type", "text/event-stream")
            .body(Body::from_stream(body))
            .unwrap()
    }));
    let hits = Arc::new(AtomicUsize::new(0));
    let Some(world) = world_with(100_000, MODEL, upstream, hits).await else {
        return;
    };

    let response = world.call().await;
    let _ = response.bytes().await;

    let (status, _, actual) = world.unsettled().await;
    assert_eq!((status.as_str(), actual), ("reserved", None));
}

#[tokio::test]
async fn spec_117_a_settled_call_leaves_room_the_estimate_had_taken() {
    let body = r#"{"usage":{"input_tokens":10,"output_tokens":10}}"#;
    let hits = Arc::new(AtomicUsize::new(0));
    let Some(world) = world_with(2, MODEL, canned("application/json", body), hits).await else {
        return;
    };

    assert_eq!(world.call().await.status(), 200);
    world.settled().await;
    let second = world.call().await;
    assert_eq!(second.status(), 200);
}

#[tokio::test]
async fn spec_117_a_price_set_by_an_admin_is_used_by_the_next_estimate() {
    let Some(world) = world(100).await else {
        return;
    };
    let organization: Uuid = sqlx::query_scalar("SELECT organization_id FROM runs WHERE id = $1")
        .bind(world.run_id.0)
        .fetch_one(&world.owner)
        .await
        .unwrap();
    let admin = matos_core::domain::authorization::Subject {
        id: "admin-1".into(),
        organization_id: OrganizationId(organization),
        actor: None,
        is_admin: true,
    };
    let dear = world
        .usecase
        .set_model_price(
            admin.clone(),
            ProviderKind::Anthropic,
            MODEL.into(),
            2_000_000,
            1_000_000_000,
        )
        .await;
    dear.unwrap();

    let refused = world.call().await;

    assert_eq!(refused.status(), 402);
    assert_eq!(world.upstream_hits.load(Ordering::SeqCst), 0);
    world
        .usecase
        .set_model_price(
            admin,
            ProviderKind::Anthropic,
            MODEL.into(),
            2_000_000,
            10_000_000,
        )
        .await
        .unwrap();
    let allowed = world.call().await;
    assert_eq!(allowed.status(), 200);
    assert_eq!(world.upstream_hits.load(Ordering::SeqCst), 1);
}
