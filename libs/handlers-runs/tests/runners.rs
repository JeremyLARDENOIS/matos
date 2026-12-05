#![allow(clippy::unwrap_used)]

//! The runners and the sessions of a card, through the API. `runners` is
//! global, so each test first sends the runners of earlier tests offline.

use axum::{Extension, Router};
use chrono::{Duration, Utc};
use matos_auth::{AcceptedClients, FerrisKeyVerifier, Identity};
use matos_common::{AgentId, CardId, OrganizationId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{
        agent::SecretToken, authorization::Subject, card::service::CreateCard,
        crew::service::CreateAgent, run::service::SubmitTranscript,
    },
    infrastructure::postgres,
};
use matos_handlers::{AppState, Caller};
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
        },
        organization: organization.clone(),
        token: SecretToken::new("user-token"),
    };
    let app: Router = matos_handlers_runs::router()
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
                self.member(),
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
