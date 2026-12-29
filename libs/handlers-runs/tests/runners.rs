#![allow(clippy::unwrap_used)]

//! The runners and the sessions of a card, through the API. `runners` is
//! global, so each test first sends the runners of earlier tests offline.

use std::sync::Arc;

use axum::{Extension, Router};
use chrono::{Duration, Utc};
use matos_auth::{AcceptedClients, FerrisKeyVerifier, Identity};
use matos_bus_iggy::{IggyArgs, raw::RawBus, runner::RunnerJobs};
use matos_common::{AgentId, CardId, OrganizationId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{
        agent::SecretToken, authorization::Subject, card::service::CreateCard,
        crew::service::CreateAgent, run::service::SubmitTranscript,
    },
    infrastructure::postgres,
};
use matos_handlers::{AppState, Caller, RunnerHandle, Runners};
use matos_runner_protocol::{Envelope, Harness, IntegrationMode, JOBS_TOPIC, Job, TurnRole};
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
    fixture_with(None).await
}

fn iggy_args() -> Option<IggyArgs> {
    let Ok(address) = std::env::var("IGGY_ADDRESS") else {
        if std::env::var("REQUIRE_IGGY").as_deref() == Ok("1") {
            panic!("IGGY_ADDRESS is required when REQUIRE_IGGY=1")
        }
        return None;
    };
    Some(IggyArgs {
        address,
        username: "iggy".into(),
        password: "iggy".into(),
        stream: format!("test-{}", Uuid::now_v7().simple()),
        partitions: 1,
    })
}

async fn drop_stream(args: &IggyArgs) {
    use iggy::prelude::*;
    let Ok(client) = IggyClient::builder()
        .with_tcp()
        .with_server_address(args.address.clone())
        .build()
    else {
        return;
    };
    if client.connect().await.is_ok()
        && client
            .login_user(&args.username, &args.password)
            .await
            .is_ok()
        && let Ok(stream) = Identifier::from_str_value(&args.stream)
    {
        let _ = client.delete_stream(&stream).await;
    }
}

async fn fixture_with(runners: Option<Arc<Runners>>) -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    sqlx::query("UPDATE runners SET last_seen_at = now() - interval '1 day'")
        .execute(&pool)
        .await
        .unwrap();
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
    let mut app: Router = matos_handlers_runs::router()
        .layer(Extension(caller))
        .with_state(state);
    if let Some(runners) = runners {
        app = app.layer(Extension(RunnerHandle(runners)));
    }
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

fn unique(prefix: &str) -> String {
    format!("{prefix}{}", &Uuid::now_v7().simple().to_string()[20..])
}

impl Fixture {
    fn member(&self) -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id: self.organization.id,
            actor: None,
            is_admin: false,
        }
    }

    async fn runner(&self, id: &str, seen_secs_ago: i64, harnesses: Value) {
        sqlx::query(
            "INSERT INTO runners (id, name, harnesses, labels, heartbeat_secs, last_seen_at)
             VALUES ($1, $2, $3, '[\"local\"]', 30, $4)",
        )
        .bind(id)
        .bind(format!("machine {id}"))
        .bind(harnesses)
        .bind(Utc::now() - Duration::seconds(seen_secs_ago))
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn card_with_agent(&self) -> (CardId, AgentId) {
        let agent = self
            .usecase
            .create_crew_agent(
                Subject {
                    is_admin: true,
                    ..self.member()
                },
                CreateAgent {
                    slug: unique("dev"),
                    name: "Dev".into(),
                    role: String::new(),
                    description: String::new(),
                    model: "claude-opus-5".into(),
                    hue: 0,
                    reports_to: None,
                    instructions: String::new(),
                    connector_grants: vec![],
                    repository_grants: vec![],
                },
            )
            .await
            .unwrap();
        let card = self
            .usecase
            .create_card(
                self.member(),
                CreateCard {
                    title: "Implémente le parser".into(),
                    description: String::new(),
                    provenance: None,
                    run_id: None,
                    attributes: Default::default(),
                },
            )
            .await
            .unwrap();
        (card.id, agent.id)
    }

    async fn session(
        &self,
        card: CardId,
        agent: AgentId,
        runner: &str,
        status: &str,
        minutes_ago: i64,
    ) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO sessions (id, organization_id, card_id, agent_id, runner_id, harness,
                                   cli_session_id, branch, status, created_at)
             VALUES ($1, $2, $3, $4, $5, 'codex', 'thread-1', $6, $7, $8)",
        )
        .bind(id)
        .bind(self.organization.id.0)
        .bind(card.0)
        .bind(agent.0)
        .bind(runner)
        .bind(format!("matos/{}", &id.simple().to_string()[22..]))
        .bind(status)
        .bind(Utc::now() - Duration::minutes(minutes_ago))
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    /// A queued run made a turn of the session.
    async fn turn(&self, session: Uuid) -> Uuid {
        let run = self
            .usecase
            .submit_transcript(SubmitTranscript {
                subject: self.member(),
                title: "Tour".into(),
                body: "Alice : je m'occupe du devis.".into(),
                metadata: Default::default(),
                choice: Default::default(),
            })
            .await
            .unwrap()
            .run_id;
        sqlx::query("UPDATE runs SET session_id = $1 WHERE id = $2")
            .bind(session)
            .bind(run.0)
            .execute(&self.pool)
            .await
            .unwrap();
        run.0
    }

    /// A finished turn of the session on the card, on `acme/web` from
    /// `main`.
    async fn card_turn(&self, card: CardId, session: Uuid) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO runs (id, organization_id, initiated_by, status, pipeline, created_at,
                               card_id, repository, base_branch, session_id)
             VALUES ($1, $2, 'user-1', 'succeeded', '{execute}', now(), $3, 'acme/web', 'main', $4)",
        )
        .bind(id)
        .bind(self.organization.id.0)
        .bind(card.0)
        .bind(session)
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    async fn integrate(
        &self,
        card: CardId,
        session: Uuid,
        body: Value,
    ) -> (reqwest::StatusCode, Value) {
        let response = reqwest::Client::new()
            .post(format!(
                "{}/api/v1/cards/{}/sessions/{session}/integrate",
                self.base, card.0
            ))
            .json(&body)
            .send()
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap())
    }

    async fn review(&self, card: CardId, session: Uuid) -> (reqwest::StatusCode, Value) {
        let response = reqwest::Client::new()
            .post(format!(
                "{}/api/v1/cards/{}/sessions/{session}/review",
                self.base, card.0
            ))
            .send()
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap())
    }

    async fn get(&self, path: &str) -> (reqwest::StatusCode, Value) {
        let response = reqwest::get(format!("{}{path}", self.base)).await.unwrap();
        let status = response.status();
        (status, response.json().await.unwrap())
    }

    async fn close(&self, card: CardId, session: Uuid) -> (reqwest::StatusCode, Value) {
        let response = reqwest::Client::new()
            .post(format!(
                "{}/api/v1/cards/{}/sessions/{session}/close",
                self.base, card.0
            ))
            .send()
            .await
            .unwrap();
        let status = response.status();
        (status, response.json().await.unwrap())
    }
}

#[tokio::test]
async fn the_runners_come_back_with_their_clis_and_whether_they_are_online() {
    let Some(f) = fixture().await else { return };
    let online = unique("on");
    let offline = unique("off");
    f.runner(
        &online,
        5,
        json!([{"harness": "claude", "version": "2.1.0", "signed_in": true},
               {"harness": "codex", "version": null, "signed_in": null}]),
    )
    .await;
    f.runner(&offline, 3600, json!([])).await;

    let (status, body) = f.get("/api/v1/runners").await;

    assert_eq!(status, 200);
    let items = body["items"].as_array().unwrap();
    let find = |id: &str| items.iter().find(|item| item["id"] == id).unwrap().clone();
    let online = find(&online);
    assert_eq!(online["online"], true);
    assert_eq!(online["labels"], json!(["local"]));
    assert_eq!(online["heartbeat_secs"], 30);
    assert_eq!(
        online["harnesses"],
        json!([
            {"cli": "claude", "version": "2.1.0", "signed_in": true},
            {"cli": "codex", "version": null, "signed_in": null},
        ])
    );
    assert!(online["last_seen_at"].is_string());
    assert_eq!(find(&offline)["online"], false);
}

#[tokio::test]
async fn a_cards_sessions_come_back_newest_first_and_only_its_own() {
    let Some(f) = fixture().await else { return };
    let runner = unique("r");
    f.runner(&runner, 5, json!([])).await;
    let (card, agent) = f.card_with_agent().await;
    let (other_card, _) = f.card_with_agent().await;
    let older = f.session(card, agent, &runner, "closed", 60).await;
    let newer = f.session(card, agent, &runner, "active", 5).await;
    f.session(other_card, agent, &runner, "active", 1).await;

    let (status, body) = f.get(&format!("/api/v1/cards/{}/sessions", card.0)).await;

    assert_eq!(status, 200);
    let items = body["items"].as_array().unwrap();
    let ids: Vec<&str> = items.iter().map(|s| s["id"].as_str().unwrap()).collect();
    assert_eq!(ids, [newer.to_string(), older.to_string()]);
    assert_eq!(items[0]["status"], "active");
    assert_eq!(items[0]["runner_id"], runner.as_str());
    assert_eq!(items[0]["harness"], "codex");
    assert_eq!(items[0]["agent_id"], agent.0.to_string());
    assert_eq!(items[0]["cli_session_id"], "thread-1");
    assert!(items[0]["branch"].as_str().unwrap().starts_with("matos/"));
    assert_eq!(items[1]["status"], "closed");

    let (status, _) = f
        .get(&format!("/api/v1/cards/{}/sessions", Uuid::now_v7()))
        .await;
    assert_eq!(status, 404);
}

#[tokio::test]
async fn closing_a_session_ends_it_once_no_turn_is_going() {
    let Some(f) = fixture().await else { return };
    let runner = unique("r");
    f.runner(&runner, 5, json!([])).await;
    let (card, agent) = f.card_with_agent().await;
    let (other_card, _) = f.card_with_agent().await;
    let session = f.session(card, agent, &runner, "active", 5).await;
    let turn = f.turn(session).await;

    let (status, body) = f.close(card, session).await;
    assert_eq!(status, 409, "{body}");

    sqlx::query("UPDATE runs SET status = 'succeeded' WHERE id = $1")
        .bind(turn)
        .execute(&f.pool)
        .await
        .unwrap();
    let (status, _) = f.close(other_card, session).await;
    assert_eq!(status, 404);

    let (status, body) = f.close(card, session).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["id"], session.to_string());
    assert_eq!(body["status"], "closed");

    let (status, _) = f.close(card, session).await;
    assert_eq!(status, 409);
    let (_, sessions) = f.get(&format!("/api/v1/cards/{}/sessions", card.0)).await;
    assert_eq!(sessions["items"][0]["status"], "closed");
}

#[tokio::test]
async fn integrating_needs_the_runners() {
    let Some(f) = fixture().await else { return };
    let runner = unique("r");
    f.runner(&runner, 5, json!([])).await;
    let (card, agent) = f.card_with_agent().await;
    let session = f.session(card, agent, &runner, "active", 5).await;
    f.card_turn(card, session).await;

    let (status, body) = f.integrate(card, session, json!({})).await;

    assert_eq!(status, 409, "{body}");
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("AGENT_EXECUTOR=runner")
    );
}

#[tokio::test]
async fn integrating_a_session_asks_its_runner_once_no_turn_is_going() {
    let Some(args) = iggy_args() else {
        eprintln!("skipped: IGGY_ADDRESS is unset");
        return;
    };
    let jobs = RunnerJobs::connect(&args).await.unwrap();
    let raw = RawBus::connect(&args, &[]).await.unwrap();
    let mut job_reader = raw.subscribe(JOBS_TOPIC, "a-runner").await.unwrap();
    let runners = Arc::new(Runners {
        jobs,
        settings: matos_core::domain::runner::RunnerSettings {
            git_url_template: "git@forge.test:{repository}.git".into(),
            default_base_branch: "main".into(),
            deadline_secs: 600,
            push: true,
            integration_mode: IntegrationMode::PullRequest,
            target_branch: None,
            review: Default::default(),
        },
    });
    let Some(f) = fixture_with(Some(runners)).await else {
        drop_stream(&args).await;
        return;
    };
    let runner = unique("r");
    f.runner(&runner, 5, json!([])).await;
    let (card, agent) = f.card_with_agent().await;
    let session = f.session(card, agent, &runner, "active", 5).await;

    let (status, body) = f.integrate(card, session, json!({})).await;
    assert_eq!(status, 409, "nothing to integrate before a turn: {body}");
    let going = f.turn(session).await;
    f.card_turn(card, session).await;
    let (status, body) = f.integrate(card, session, json!({})).await;
    assert_eq!(status, 409, "a turn is going: {body}");
    sqlx::query("UPDATE runs SET status = 'succeeded' WHERE id = $1")
        .bind(going)
        .execute(&f.pool)
        .await
        .unwrap();
    let (status, body) = f
        .integrate(card, session, json!({"target_branch": "a b"}))
        .await;
    assert_eq!(status, 422, "{body}");

    let (status, body) = f
        .integrate(
            card,
            session,
            json!({"mode": "direct", "target_branch": "release"}),
        )
        .await;

    assert_eq!(status, 202, "{body}");
    assert_eq!(body["integration"]["pending"], true);
    assert_eq!(body["integration"]["mode"], "direct");
    assert_eq!(body["integration"]["target_branch"], "release");
    let (status, _) = f.integrate(card, session, json!({})).await;
    assert_eq!(status, 409, "an integration already waits");
    let (_, sessions) = f.get(&format!("/api/v1/cards/{}/sessions", card.0)).await;
    assert_eq!(sessions["items"][0]["integration"]["pending"], true);

    let mut read = Vec::new();
    for _ in 0..20 {
        read = job_reader.poll(10).await.unwrap();
        if !read.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let job = Envelope::<Job>::decode(&read[0].messages[0].payload).unwrap();
    let Job::SessionIntegrate(job) = job.body else {
        panic!("an integration job, got {:?}", job.body);
    };
    assert_eq!(job.session_id, session);
    assert_eq!(job.runner_id.as_str(), runner);
    assert_eq!(job.mode, IntegrationMode::Direct);
    assert_eq!(job.target_branch, "release");
    assert_eq!(job.repository, "git@forge.test:acme/web.git");

    drop_stream(&args).await;
}

#[tokio::test]
async fn reviewing_needs_the_runners() {
    let Some(f) = fixture().await else {
        return;
    };
    let runner = unique("r");
    f.runner(&runner, 5, json!([])).await;
    let (card, agent) = f.card_with_agent().await;
    let session = f.session(card, agent, &runner, "active", 5).await;
    f.card_turn(card, session).await;

    let (status, body) = f.review(card, session).await;

    assert_eq!(status, 409, "{body}");
    assert!(
        body["message"]
            .as_str()
            .unwrap()
            .contains("AGENT_EXECUTOR=runner")
    );
}

#[tokio::test]
async fn reviewing_a_session_asks_the_other_cli_once_no_turn_is_going() {
    let Some(args) = iggy_args() else {
        eprintln!("skipped: IGGY_ADDRESS is unset");
        return;
    };
    let jobs = RunnerJobs::connect(&args).await.unwrap();
    let raw = RawBus::connect(&args, &[]).await.unwrap();
    let mut job_reader = raw.subscribe(JOBS_TOPIC, "a-runner").await.unwrap();
    let runners = Arc::new(Runners {
        jobs,
        settings: matos_core::domain::runner::RunnerSettings {
            git_url_template: "git@forge.test:{repository}.git".into(),
            default_base_branch: "main".into(),
            deadline_secs: 600,
            push: true,
            integration_mode: IntegrationMode::PullRequest,
            target_branch: None,
            review: Default::default(),
        },
    });
    let Some(f) = fixture_with(Some(runners)).await else {
        drop_stream(&args).await;
        return;
    };
    let alone = unique("r");
    f.runner(
        &alone,
        5,
        json!([{"harness": "codex", "version": "0.174.0", "signed_in": true}]),
    )
    .await;
    let (card, agent) = f.card_with_agent().await;
    let lonely = f.session(card, agent, &alone, "active", 10).await;
    f.card_turn(card, lonely).await;
    let (status, body) = f.review(card, lonely).await;
    assert_eq!(status, 409, "Codex alone cannot review Codex: {body}");
    assert!(body["message"].as_str().unwrap().contains("relecteur"));

    let runner = unique("r");
    f.runner(
        &runner,
        5,
        json!([
            {"harness": "codex", "version": "0.174.0", "signed_in": true},
            {"harness": "claude", "version": "2.1.336", "signed_in": true},
        ]),
    )
    .await;
    let (card, agent) = f.card_with_agent().await;
    let session = f.session(card, agent, &runner, "active", 5).await;
    let (status, body) = f.review(card, session).await;
    assert_eq!(status, 409, "nothing to review before a turn: {body}");
    let going = f.turn(session).await;
    f.card_turn(card, session).await;
    let (status, body) = f.review(card, session).await;
    assert_eq!(status, 409, "a turn is going: {body}");
    sqlx::query("UPDATE runs SET status = 'succeeded' WHERE id = $1")
        .bind(going)
        .execute(&f.pool)
        .await
        .unwrap();

    let (status, body) = f.review(card, session).await;

    assert_eq!(status, 202, "{body}");
    assert_eq!(body["review"]["state"], "reviewing");
    let (status, body) = f.review(card, session).await;
    assert_eq!(status, 409, "the review is going: {body}");
    let (_, sessions) = f.get(&format!("/api/v1/cards/{}/sessions", card.0)).await;
    let listed = &sessions["items"][0]["review"];
    assert_eq!(listed["state"], "reviewing");
    assert_eq!(listed["last"]["harness"], "claude");
    assert_eq!(listed["last"]["reduced_independence"], false);
    assert_eq!(listed["last"]["automatic"], false);
    assert_eq!(listed["last"]["verdict"], Value::Null);

    let mut read = Vec::new();
    for _ in 0..20 {
        read = job_reader.poll(10).await.unwrap();
        if !read.is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let job = Envelope::<Job>::decode(&read[0].messages[0].payload).unwrap();
    let Job::TurnStart(turn) = job.body else {
        panic!("a reviewer's turn, got {:?}", job.body);
    };
    assert_eq!(turn.session_id, session);
    assert_eq!(turn.role, TurnRole::Reviewer);
    assert_eq!(turn.harness, Harness::Claude);
    assert_eq!(turn.cli_session_id, None);
    assert!(!turn.push);
    assert_eq!(turn.run_id.to_string(), listed["last"]["run_id"]);

    drop_stream(&args).await;
}
