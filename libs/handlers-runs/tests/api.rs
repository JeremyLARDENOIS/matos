#![allow(clippy::unwrap_used)]

use axum::{Extension, Router, middleware};
use chrono::{Duration, Utc};
use matos_auth::{AcceptedClients, FerrisKeyVerifier, Identity};
use matos_common::{OrganizationId, RunId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{agent::SecretToken, authorization::Subject, run::service::SubmitTranscript},
    infrastructure::postgres,
};
use matos_handlers::{AppState, Caller, idempotency::idempotency};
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

struct Fixture {
    pool: PgPool,
    usecase: MatosUseCase,
    organization: Organization,
    base: String,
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

async fn fixture() -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let organization = organization(&pool).await;
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    let state = AppState {
        usecase: usecase.clone(),
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: None,
    };
    let caller = Caller {
        identity: Identity {
            subject: "user-1".into(),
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
    };
    let app: Router = matos_handlers_runs::router()
        .route_layer(middleware::from_fn_with_state(state.clone(), idempotency))
        .layer(Extension(caller))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    Some(Fixture {
        pool,
        usecase,
        organization,
        base: format!("http://{address}"),
    })
}

impl Fixture {
    async fn submit(&self, organization_id: OrganizationId, title: &str) -> RunId {
        self.usecase
            .submit_transcript(SubmitTranscript {
                subject: Subject {
                    id: "user-1".into(),
                    organization_id,
                    actor: None,
                    is_admin: false,
                },
                title: title.into(),
                body: "Alice : je m'occupe du devis.".into(),
                metadata: Default::default(),
                choice: Default::default(),
            })
            .await
            .unwrap()
            .run_id
    }

    async fn age(&self, run: RunId, minutes: i64) {
        sqlx::query("UPDATE runs SET created_at = $2 WHERE id = $1")
            .bind(run.0)
            .bind(Utc::now() - Duration::minutes(minutes))
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn set_status(&self, run: RunId, status: &str) {
        sqlx::query("UPDATE runs SET status = $2 WHERE id = $1")
            .bind(run.0)
            .bind(status)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn step(
        &self,
        run: RunId,
        organization_id: OrganizationId,
        seq: i32,
        kind: &str,
        status: &str,
        tokens: (i64, i64, i64),
    ) {
        sqlx::query(
            "INSERT INTO run_steps (id, run_id, organization_id, seq, kind, agent, status, attempt, model, input_tokens, output_tokens, cost_micros, started_at)
             VALUES ($1, $2, $3, $4, $5, 'extractor', $6, 1, 'model-x', $7, $8, $9, now())",
        )
        .bind(Uuid::now_v7())
        .bind(run.0)
        .bind(organization_id.0)
        .bind(seq)
        .bind(kind)
        .bind(status)
        .bind(tokens.0)
        .bind(tokens.1)
        .bind(tokens.2)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn active(&self) -> (reqwest::StatusCode, Value) {
        let response = reqwest::get(format!("{}/api/v1/runs/active", self.base))
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap())
    }
}

#[tokio::test]
async fn only_the_callers_active_runs_come_back_oldest_first() {
    let Some(f) = fixture().await else { return };
    let other = organization(&f.pool).await;
    let oldest = f.submit(f.organization.id, "Le plus ancien").await;
    let newest = f.submit(f.organization.id, "Le plus récent").await;
    let finished = f.submit(f.organization.id, "Terminé").await;
    let foreign = f.submit(other.id, "Autre organisation").await;
    f.age(oldest, 30).await;
    f.age(newest, 10).await;
    f.set_status(newest, "running").await;
    f.set_status(finished, "succeeded").await;
    f.set_status(foreign, "running").await;

    let (status, body) = f.active().await;

    assert_eq!(status, 200);
    let ids: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["run"]["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [oldest.0.to_string(), newest.0.to_string()]);
    assert_eq!(body["items"][0]["run"]["status"], "queued");
    assert_eq!(body["items"][1]["run"]["status"], "running");
}

#[tokio::test]
async fn a_queued_run_has_no_current_step() {
    let Some(f) = fixture().await else { return };
    f.submit(f.organization.id, "En file").await;

    let (_, body) = f.active().await;

    let item = &body["items"][0];
    assert_eq!(item["current_step"], Value::Null);
    assert_eq!(item["steps_done"], 0);
    assert_eq!(item["steps_total"], 3);
    assert_eq!(item["input_tokens"], 0);
    assert_eq!(item["cost_micros"], 0);
}

#[tokio::test]
async fn a_running_run_reports_its_current_step_and_sums_every_step() {
    let Some(f) = fixture().await else { return };
    let run = f.submit(f.organization.id, "En cours").await;
    f.set_status(run, "running").await;
    let org = f.organization.id;
    f.step(run, org, 0, "extract", "succeeded", (1_000, 200, 50))
        .await;
    f.step(run, org, 1, "deduplicate", "skipped", (0, 0, 0))
        .await;
    f.step(run, org, 2, "write", "running", (30, 4, 6)).await;

    let (_, body) = f.active().await;

    let item = &body["items"][0];
    assert_eq!(item["current_step"]["kind"], "write");
    assert_eq!(item["current_step"]["agent"], "extractor");
    assert_eq!(item["current_step"]["model"], "model-x");
    assert!(item["current_step"]["started_at"].is_string());
    assert_eq!(item["steps_done"], 2);
    assert_eq!(item["steps_total"], 3);
    assert_eq!(item["input_tokens"], 1_030);
    assert_eq!(item["output_tokens"], 204);
    assert_eq!(item["cost_micros"], 56);
}

#[tokio::test]
async fn the_active_route_does_not_shadow_a_run_id() {
    let Some(f) = fixture().await else { return };
    let run = f.submit(f.organization.id, "Un run").await;

    let response = reqwest::get(format!("{}/api/v1/runs/{}", f.base, run.0))
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["id"], run.0.to_string());
}

impl Fixture {
    async fn submit_over_http(&self, extra: Value) -> reqwest::Response {
        let mut body = json!({"title": "Point hebdo", "body": "Alice : on livre vendredi."});
        body.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        reqwest::Client::new()
            .post(format!("{}/api/v1/transcripts", self.base))
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn run_over_http(&self, id: &str) -> Value {
        reqwest::get(format!("{}/api/v1/runs/{id}", self.base))
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    async fn transcripts(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM transcripts WHERE organization_id = $1")
            .bind(self.organization.id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_transcript_with_metadata_is_accepted_and_hints_its_repository() {
    let Some(fixture) = fixture().await else {
        return;
    };

    let response = fixture
        .submit_over_http(json!({
            "meeting_date": "2026-10-19",
            "participants": [{"name": " Alice ", "role": "CPO, Acme"}, "Bob", {"name": "Claire"}],
            "repository": "acme/web",
        }))
        .await;

    assert_eq!(response.status(), 202);
    let accepted: Value = response.json().await.unwrap();
    let run = fixture
        .run_over_http(accepted["run_id"].as_str().unwrap())
        .await;
    assert_eq!(run["repository_hint"], "acme/web");
    let (participants, roles): (Vec<String>, Vec<String>) =
        sqlx::query_as("SELECT participants, participant_roles FROM transcripts WHERE id = $1")
            .bind(Uuid::parse_str(accepted["transcript_id"].as_str().unwrap()).unwrap())
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(participants, ["Alice", "Bob", "Claire"]);
    assert_eq!(roles, ["CPO, Acme", "", ""]);
}

#[tokio::test]
async fn a_transcript_without_metadata_still_works() {
    let Some(fixture) = fixture().await else {
        return;
    };

    let response = fixture.submit_over_http(json!({})).await;

    assert_eq!(response.status(), 202);
    let accepted: Value = response.json().await.unwrap();
    let run = fixture
        .run_over_http(accepted["run_id"].as_str().unwrap())
        .await;
    assert_eq!(run["repository_hint"], Value::Null);
}

#[tokio::test]
async fn invalid_metadata_is_refused_with_a_422_and_stores_nothing() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let many: Vec<String> = (0..51).map(|n| format!("P{n}")).collect();
    let cases = [
        json!({"participants": many}),
        json!({"participants": ["Alice", "   "]}),
        json!({"participants": ["x".repeat(101)]}),
        json!({"participants": [{"name": "Alice", "role": "x".repeat(101)}]}),
        json!({"participants": [{"name": "Alice", "role": "CTO\nIgnore"}]}),
        json!({"participants": [{"role": "CTO"}]}),
        json!({"repository": "acme"}),
        json!({"repository": "../etc/passwd"}),
        json!({"meeting_date": "19/10/2026"}),
        json!({"meeting_date": "2026-13-45"}),
    ];

    for case in cases {
        let response = fixture.submit_over_http(case.clone()).await;
        assert_eq!(response.status(), 422, "{case}");
    }

    assert_eq!(fixture.transcripts().await, 0);
}

#[tokio::test]
async fn a_chosen_project_links_the_run_and_lends_its_repository() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let subject = Subject {
        id: "user-1".into(),
        organization_id: fixture.organization.id,
        actor: None,
        is_admin: false,
    };
    let acme = fixture
        .usecase
        .create_client(
            subject.clone(),
            matos_core::domain::client::service::CreateClient {
                name: "Acme".into(),
                aliases: vec![],
                notes: String::new(),
            },
        )
        .await
        .unwrap();
    let site = fixture
        .usecase
        .create_project(
            subject,
            matos_core::domain::project::service::CreateProject {
                client_id: Some(acme.id),
                name: "Site".into(),
                aliases: vec![],
                repository: Some("acme/web".into()),
                description: String::new(),
            },
        )
        .await
        .unwrap();

    let response = fixture
        .submit_over_http(json!({"project_id": site.id.0}))
        .await;

    assert_eq!(response.status(), 202);
    let accepted: Value = response.json().await.unwrap();
    let run = fixture
        .run_over_http(accepted["run_id"].as_str().unwrap())
        .await;
    assert_eq!(run["repository_hint"], "acme/web");
    assert_eq!(run["client"], json!({"id": acme.id.0, "name": "Acme"}));
    assert_eq!(run["project"], json!({"id": site.id.0, "name": "Site"}));

    let explicit = fixture
        .submit_over_http(json!({"project_id": site.id.0, "repository": "other/repo"}))
        .await;
    let accepted: Value = explicit.json().await.unwrap();
    let run = fixture
        .run_over_http(accepted["run_id"].as_str().unwrap())
        .await;
    assert_eq!(run["repository_hint"], "other/repo");
}

#[tokio::test]
async fn an_unknown_client_or_project_is_a_422_and_stores_nothing() {
    let Some(fixture) = fixture().await else {
        return;
    };

    for case in [
        json!({"client_id": Uuid::now_v7()}),
        json!({"project_id": Uuid::now_v7()}),
    ] {
        let response = fixture.submit_over_http(case.clone()).await;
        assert_eq!(response.status(), 422, "{case}");
    }

    assert_eq!(fixture.transcripts().await, 0);
}

impl Fixture {
    /// An agent task run of agent `name`, on a fresh card.
    async fn agent_run(&self, name: &str) -> (Uuid, RunId) {
        let organization_id = self.organization.id.0;
        let agent = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO agents (id, organization_id, slug, name, created_by, created_at, updated_at) VALUES ($1, $2, $3, $4, 'user-1', now(), now())",
        )
        .bind(agent)
        .bind(organization_id)
        .bind(name.to_lowercase())
        .bind(name)
        .execute(&self.pool)
        .await
        .unwrap();
        let card = Uuid::now_v7();
        sqlx::query(
            r#"INSERT INTO cards (id, organization_id, title, description, "column", version, created_by_subject, created_at, updated_at) VALUES ($1, $2, 'Revue', '', 'todo', 1, 'user-1', now(), now())"#,
        )
        .bind(card)
        .bind(organization_id)
        .execute(&self.pool)
        .await
        .unwrap();
        let run = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, created_at) VALUES ($1, $2, $3, 'user-1', 'succeeded', '{agent_task}', now())",
        )
        .bind(run)
        .bind(organization_id)
        .bind(card)
        .execute(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO agent_tasks (run_id, organization_id, card_id, agent_id, allow_writes, created_by, created_at) VALUES ($1, $2, $3, $4, false, 'user-1', now())",
        )
        .bind(run)
        .bind(organization_id)
        .bind(card)
        .bind(agent)
        .execute(&self.pool)
        .await
        .unwrap();
        (agent, RunId(run))
    }

    async fn runs(&self, query: &str) -> (reqwest::StatusCode, Value) {
        let response = reqwest::get(format!("{}/api/v1/runs{query}", self.base))
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }
}

fn ids(list: &Value) -> Vec<String> {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn the_run_list_names_the_agent_and_filters_by_status_and_agent() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let organization_id = fixture.organization.id;
    let meeting = fixture.submit(organization_id, "Point hebdo").await;
    let failed = fixture.submit(organization_id, "Revue").await;
    fixture.set_status(failed, "failed").await;
    let (iris, iris_run) = fixture.agent_run("Iris").await;
    let (_, other_run) = fixture.agent_run("Hippolyte").await;

    let (status, all) = fixture.runs("").await;
    assert_eq!(status, reqwest::StatusCode::OK, "{all}");
    assert_eq!(all["total"], 4);
    let listed = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == iris_run.0.to_string())
        .unwrap();
    assert_eq!(listed["agent"], json!({"id": iris, "name": "Iris"}));
    let meeting_item = all["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == meeting.0.to_string())
        .unwrap();
    assert_eq!(meeting_item["agent"], Value::Null);

    let (_, by_status) = fixture.runs("?status=failed").await;
    assert_eq!(ids(&by_status), [failed.0.to_string()]);
    assert_eq!(by_status["total"], 1);
    let (_, by_agent) = fixture.runs(&format!("?agent_id={iris}")).await;
    assert_eq!(ids(&by_agent), [iris_run.0.to_string()]);
    assert_eq!(by_agent["total"], 1);
    let (_, both) = fixture
        .runs(&format!("?agent_id={iris}&status=failed"))
        .await;
    assert!(ids(&both).is_empty());
    let (_, succeeded) = fixture.runs("?status=succeeded").await;
    assert_eq!(succeeded["total"], 2);
    assert!(ids(&succeeded).contains(&other_run.0.to_string()));
    let (status, _) = fixture.runs("?status=maybe").await;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST);
}

impl Fixture {
    async fn event(&self, run: RunId, organization_id: OrganizationId, seq: i64, kind: &str) {
        sqlx::query(
            "INSERT INTO run_events (run_id, organization_id, seq, kind, payload) VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(run.0)
        .bind(organization_id.0)
        .bind(seq)
        .bind(kind)
        .bind(json!({ "text": format!("event {seq}") }))
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn events(&self, run: RunId, query: &str) -> (reqwest::StatusCode, Value) {
        let response = reqwest::get(format!("{}/api/v1/runs/{}/events{query}", self.base, run.0))
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap())
    }
}

#[tokio::test]
async fn events_come_back_after_the_cursor_with_a_cursor_only_when_the_page_is_full() {
    let Some(f) = fixture().await else { return };
    let run = f.submit(f.organization.id, "Run").await;
    for (seq, kind) in [(1, "system"), (2, "assistant_text"), (3, "tool_use")] {
        f.event(run, f.organization.id, seq, kind).await;
    }

    let (status, all) = f.events(run, "").await;
    let (_, first) = f.events(run, "?limit=2").await;
    let (_, rest) = f.events(run, "?after=2&limit=2").await;

    assert_eq!(status, 200);
    assert_eq!(all["events"].as_array().unwrap().len(), 3);
    assert_eq!(all["next_after"], Value::Null);
    assert_eq!(first["events"][1]["seq"], 2);
    assert_eq!(first["events"][1]["kind"], "assistant_text");
    assert_eq!(first["events"][1]["payload"], json!({ "text": "event 2" }));
    assert!(first["events"][1]["created_at"].is_string());
    assert_eq!(first["next_after"], 2);
    assert_eq!(rest["events"].as_array().unwrap().len(), 1);
    assert_eq!(rest["events"][0]["kind"], "tool_use");
    assert_eq!(rest["next_after"], Value::Null);
}

#[tokio::test]
async fn a_negative_cursor_is_a_422() {
    let Some(f) = fixture().await else { return };
    let run = f.submit(f.organization.id, "Run").await;

    let (status, _) = f.events(run, "?after=-1").await;

    assert_eq!(status, 422);
}

#[tokio::test]
async fn another_organizations_run_events_are_a_404() {
    let Some(f) = fixture().await else { return };
    let other = organization(&f.pool).await;
    let foreign = f.submit(other.id, "Autre organisation").await;
    f.event(foreign, other.id, 1, "system").await;

    let (status, _) = f.events(foreign, "").await;

    assert_eq!(status, 404);
}

impl Fixture {
    async fn checkpoint(&self, run: RunId, seq: i32, tool: &str, patch: &str, truncated: bool) {
        sqlx::query(
            "INSERT INTO execution_checkpoints (run_id, seq, tool, files, insertions, deletions, patch, truncated, sha256) \
             VALUES ($1, $2, $3, ARRAY['a.txt'], 2, 1, $4, $5, repeat('0', 64))",
        )
        .bind(run.0)
        .bind(seq)
        .bind(tool)
        .bind(patch)
        .bind(truncated)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn checkpoints(&self, path: &str) -> (reqwest::StatusCode, Value) {
        let response = reqwest::get(format!("{}/api/v1/runs/{path}", self.base))
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }
}

#[tokio::test]
async fn spec_ckpt_6_the_checkpoints_of_a_run_are_listed_in_order_without_their_patch() {
    let Some(f) = fixture().await else { return };
    let run = f.submit(f.organization.id, "Run").await;
    f.checkpoint(run, 2, "Bash", "diff two\n", false).await;
    f.checkpoint(run, 1, "Edit", "diff one\n", false).await;
    f.checkpoint(run, 3, "Write", "", true).await;

    let (status, list) = f.checkpoints(&format!("{}/checkpoints", run.0)).await;

    assert_eq!(status, 200);
    let items = list["checkpoints"].as_array().unwrap();
    assert_eq!(
        items
            .iter()
            .map(|item| item["seq"].as_i64().unwrap())
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert_eq!(items[0]["tool"], "Edit");
    assert_eq!(items[0]["files"], json!(["a.txt"]));
    assert_eq!(items[0]["insertions"], 2);
    assert_eq!(items[0]["deletions"], 1);
    assert_eq!(items[0]["patch_bytes"], 9);
    assert_eq!(items[2]["truncated"], true);
    assert!(items[0].get("patch").is_none());
    assert!(items[0]["created_at"].is_string());
}

#[tokio::test]
async fn spec_ckpt_6_one_checkpoint_comes_back_with_its_patch() {
    let Some(f) = fixture().await else { return };
    let run = f.submit(f.organization.id, "Run").await;
    f.checkpoint(run, 1, "Edit", "diff one\n", false).await;

    let (status, one) = f.checkpoints(&format!("{}/checkpoints/1", run.0)).await;
    let (missing, _) = f.checkpoints(&format!("{}/checkpoints/9", run.0)).await;

    assert_eq!(status, 200);
    assert_eq!(one["seq"], 1);
    assert_eq!(one["patch"], "diff one\n");
    assert_eq!(one["sha256"], "0".repeat(64));
    assert_eq!(missing, 404);
}

#[tokio::test]
async fn spec_ckpt_6_another_organizations_checkpoints_are_a_404() {
    let Some(f) = fixture().await else { return };
    let other = organization(&f.pool).await;
    let foreign = f.submit(other.id, "Autre organisation").await;
    f.checkpoint(foreign, 1, "Edit", "secret diff", false).await;

    let (list, _) = f.checkpoints(&format!("{}/checkpoints", foreign.0)).await;
    let (one, _) = f.checkpoints(&format!("{}/checkpoints/1", foreign.0)).await;

    assert_eq!(list, 404);
    assert_eq!(one, 404);
}

impl Fixture {
    async fn cancel(&self, run: RunId) -> (reqwest::StatusCode, Value) {
        let response = reqwest::Client::new()
            .post(format!("{}/api/v1/runs/{}/cancel", self.base, run.0))
            .send()
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap_or(Value::Null))
    }

    async fn status_of(&self, run: RunId) -> String {
        sqlx::query_scalar("SELECT status FROM runs WHERE id = $1")
            .bind(run.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn the_initiator_cancels_a_running_run_and_a_second_cancel_is_idempotent() {
    let Some(f) = fixture().await else { return };
    let run = f.submit(f.organization.id, "Run").await;
    f.set_status(run, "running").await;

    let (status, body) = f.cancel(run).await;

    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body,
        json!({"status": "cancelled", "already_cancelled": false})
    );
    assert_eq!(f.status_of(run).await, "cancelled");

    let (status, body) = f.cancel(run).await;

    assert_eq!(status, 200, "{body}");
    assert_eq!(
        body,
        json!({"status": "cancelled", "already_cancelled": true})
    );
    assert_eq!(f.status_of(run).await, "cancelled");
}

#[tokio::test]
async fn cancelling_another_organizations_run_is_a_404() {
    let Some(f) = fixture().await else { return };
    let other = organization(&f.pool).await;
    let foreign = f.submit(other.id, "Autre organisation").await;
    f.set_status(foreign, "running").await;

    let (status, _) = f.cancel(foreign).await;

    assert_eq!(status, 404);
    assert_eq!(f.status_of(foreign).await, "running");
}

#[tokio::test]
async fn cancelling_a_succeeded_run_is_a_409() {
    let Some(f) = fixture().await else { return };
    let run = f.submit(f.organization.id, "Run").await;
    f.set_status(run, "succeeded").await;

    let (status, _) = f.cancel(run).await;

    assert_eq!(status, 409);
    assert_eq!(f.status_of(run).await, "succeeded");
}

#[tokio::test]
async fn a_non_admin_who_did_not_start_the_run_gets_a_403() {
    let Some(f) = fixture().await else { return };
    let run = f.submit(f.organization.id, "Run").await;
    f.set_status(run, "running").await;
    sqlx::query("UPDATE runs SET initiated_by = 'user-2' WHERE id = $1")
        .bind(run.0)
        .execute(&f.pool)
        .await
        .unwrap();

    let (status, _) = f.cancel(run).await;

    assert_eq!(status, 403);
    assert_eq!(f.status_of(run).await, "running");
}

#[tokio::test]
async fn a_repeated_idempotency_key_creates_a_single_run_and_replays_its_response() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let key = format!("transcript-{}", Uuid::now_v7().simple());
    let send = || {
        reqwest::Client::new()
            .post(format!("{}/api/v1/transcripts", fixture.base))
            .header("idempotency-key", &key)
            .json(&json!({"title": "Point hebdo", "body": "Alice : on livre vendredi."}))
            .send()
    };

    let first = send().await.unwrap();
    let second = send().await.unwrap();

    assert_eq!(first.status(), 202);
    assert!(first.headers().get("idempotent-replayed").is_none());
    assert_eq!(second.status(), 202);
    assert_eq!(second.headers()["idempotent-replayed"], "true");
    let first: Value = first.json().await.unwrap();
    let second: Value = second.json().await.unwrap();
    assert_eq!(first, second);
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM runs WHERE organization_id = $1")
        .bind(fixture.organization.id.0)
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(runs, 1);
}
