#![allow(clippy::unwrap_used)]

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{Extension, Json, Router, routing::get, routing::post};
use chrono::{Duration, Utc};
use matos_auth::{
    AcceptedClients, ClientCredentials, FerrisKeyTokenExchange, FerrisKeyVerifier, Identity,
};
use matos_common::{CardId, OrganizationId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{
        agent::SecretToken,
        authorization::Subject,
        card::{
            Card, Column,
            service::{CreateCard, MoveCard},
        },
        client::{Client, service::CreateClient},
        crew::{
            CrewAgent,
            service::{CreateAgent, UpdateAgent},
        },
        execution::GithubAppCredentials,
        project::{Project, service::CreateProject},
    },
    infrastructure::{crypto::SecretCipher, postgres},
};
use matos_github::{GithubApps, GithubBases};
use matos_handlers::{AppState, Caller, Delegation};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

const PEM: &str = include_str!("../../github/tests/fixtures/test-only-app-key.pem");

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

fn fresh_installation() -> i64 {
    (Uuid::now_v7().as_u128() & 0x3FFF_FFFF_FFFF_FFFF) as i64
}

async fn spawn(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

/// Served under a per-organization path: a port the OS hands out again must
/// not repeat an issuer URL, which is unique in `organizations`.
async fn fake_identity_provider(realm: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = format!("http://{}/realms/{realm}", listener.local_addr().unwrap());
    let endpoint = format!("{issuer}/token");
    let routes = Router::new()
        .route(
            "/.well-known/openid-configuration",
            get(move || async move { Json(json!({"token_endpoint": endpoint})) }),
        )
        .route(
            "/token",
            post(|| async { Json(json!({"access_token": "executor-token", "expires_in": 1800})) }),
        );
    let app = Router::new().nest(&format!("/realms/{realm}"), routes);
    tokio::spawn(async move { axum::serve(listener, app).await });
    issuer
}

async fn fake_github(calls: Arc<AtomicUsize>) -> String {
    let app = Router::new()
        .route(
            "/app/installations/{id}/access_tokens",
            post(|| async {
                Json(json!({
                    "token": "ghs_fake",
                    "expires_at": (Utc::now() + Duration::hours(1)).to_rfc3339(),
                }))
            }),
        )
        .route(
            "/installation/repositories",
            get(|| async { Json(json!({"repositories": [{"full_name": "acme/web"}]})) }),
        )
        .route(
            "/repos/{owner}/{repo}",
            get(|| async { Json(json!({"default_branch": "trunk"})) }),
        )
        .route(
            "/repos/{owner}/{repo}/issues",
            get(|| async {
                Json(json!([
                    {"number": 7, "title": "Crash on empty input", "body": "Steps to reproduce", "html_url": "https://github.com/acme/web/issues/7", "labels": [{"name": "bug"}]},
                    {"number": 8, "title": "A pull request", "body": null, "html_url": "https://github.com/acme/web/pull/8", "labels": [], "pull_request": {}},
                    {"number": 9, "title": "Dark mode", "body": null, "html_url": "https://github.com/acme/web/issues/9", "labels": []}
                ]))
            }),
        )
        .layer(axum::middleware::from_fn(
            move |request: axum::extract::Request, next: axum::middleware::Next| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    next.run(request).await
                }
            },
        ));
    spawn(app).await
}

#[derive(Clone, Copy, PartialEq)]
enum Github {
    Absent,
    Fake,
    Unreachable,
}

struct Fixture {
    github_calls: Arc<AtomicUsize>,
    pool: PgPool,
    usecase: MatosUseCase,
    organization: Organization,
    base: String,
}

async fn fixture(with_github_app: bool) -> Option<Fixture> {
    let github = if with_github_app {
        Github::Fake
    } else {
        Github::Absent
    };
    fixture_as(github, None).await
}

async fn fixture_as(github: Github, actor: Option<&str>) -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let id = Uuid::now_v7();
    let slug = format!("test-{}", id.simple());
    let issuer_url = fake_identity_provider(&slug).await;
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
    let usecase = MatosUseCase::with_test_policies(pool.clone())
        .with_cipher(SecretCipher::new(&[1u8; 32]).unwrap())
        .with_secrets_cipher(SecretCipher::new(&[2u8; 32]).unwrap());
    let state = AppState {
        usecase: usecase.clone(),
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: Some(Delegation {
            exchanger: FerrisKeyTokenExchange::new(
                Some(ClientCredentials {
                    client_id: "matos-api".into(),
                    client_secret: SecretToken::new("secret"),
                }),
                vec![],
                "matos-mcp",
            ),
            agents: vec![],
        }),
    };
    let github_calls = Arc::new(AtomicUsize::new(0));
    let base = match github {
        Github::Absent => "http://127.0.0.1:1".to_owned(),
        Github::Fake => fake_github(Arc::clone(&github_calls)).await,
        Github::Unreachable => "http://127.0.0.1:1".to_owned(),
    };
    if github != Github::Absent {
        usecase
            .save_github_app(
                Subject {
                    id: "user-1".into(),
                    organization_id: organization.id,
                    actor: None,
                    is_admin: true,
                },
                GithubAppCredentials {
                    organization_id: organization.id,
                    app_id: fresh_installation(),
                    slug: "matos-test".into(),
                    client_id: "Iv1.test".into(),
                    client_secret: SecretToken::new("oauth-secret"),
                    private_key_pem: SecretToken::new(PEM),
                    webhook_secret: SecretToken::new("hook"),
                    html_url: "https://github.com/apps/matos-test".into(),
                    owner_login: "acme".into(),
                    owner_type: "Organization".into(),
                    created_by: "user-1".into(),
                    created_at: Utc::now(),
                },
            )
            .await
            .unwrap();
    }
    let github = Arc::new(
        GithubApps::new(
            usecase.clone(),
            GithubBases {
                api_base: base.clone(),
                web_base: base,
            },
        )
        .unwrap(),
    );
    let caller = Caller {
        identity: Identity {
            subject: "user-1".into(),
            issuer: organization.issuer_url.clone(),
            client_id: "matos-console".into(),
            username: None,
            email: None,
            display_name: None,
            actor: actor.map(|client_id| matos_auth::Actor {
                sub: "service-account".into(),
                client_id: Some(client_id.to_owned()),
                act: None,
            }),
            roles: vec![],
            scopes: vec![],
            expires_at: None,
        },
        organization: organization.clone(),
        token: SecretToken::new("user-token"),
    };
    let app = matos_handlers_cards::router(
        github,
        matos_handlers_cards::routing::TaskRouting::new(
            matos_core::domain::routing::ports::MockTaskRouter::new(),
            matos_core::domain::budget::prices::PriceBook::new(Vec::new()),
        ),
    )
    .layer(Extension(caller))
    .with_state(state);
    Some(Fixture {
        github_calls,
        pool,
        usecase,
        organization,
        base: spawn(app).await,
    })
}

impl Fixture {
    fn subject(&self, is_admin: bool) -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id: self.organization.id,
            actor: None,
            is_admin,
        }
    }

    async fn connect(&self) {
        self.usecase
            .connect_github(self.subject(true), fresh_installation(), "acme".into())
            .await
            .unwrap();
    }

    async fn proposed_card(&self) -> Card {
        self.usecase
            .create_card(
                self.subject(false),
                CreateCard {
                    title: "Ajouter un CHANGELOG".into(),
                    description: "À la racine".into(),
                    provenance: None,
                    run_id: None,
                    attributes: Default::default(),
                },
            )
            .await
            .unwrap()
    }

    async fn todo_card(&self) -> Card {
        let proposed = self.proposed_card().await;
        self.usecase
            .move_card(
                self.subject(false),
                proposed.id,
                MoveCard {
                    to: Column::Todo,
                    expected_version: proposed.version,
                    run_id: None,
                },
            )
            .await
            .unwrap()
    }

    async fn execute(&self, card: &Card, repository: &str, version: i32) -> reqwest::Response {
        reqwest::Client::new()
            .post(format!(
                "{}/api/v1/cards/{}/executions",
                self.base, card.id.0
            ))
            .json(&json!({"repository": repository, "expected_version": version}))
            .send()
            .await
            .unwrap()
    }

    async fn runs(&self, card_id: CardId) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM runs WHERE card_id = $1")
            .bind(card_id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

async fn message(response: reqwest::Response) -> String {
    let body: Value = response.json().await.unwrap();
    body["message"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_member_hands_a_todo_card_to_the_executor() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.todo_card().await;

    let response = fixture.execute(&card, "acme/web", card.version).await;

    assert_eq!(response.status(), 202);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["card"]["column"], "in_progress");
    assert_eq!(body["card"]["id"], card.id.0.to_string());
    let run_id: Uuid = body["run_id"].as_str().unwrap().parse().unwrap();
    let (status, repository, base_branch): (String, String, String) =
        sqlx::query_as("SELECT status, repository, base_branch FROM runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(
        (status.as_str(), repository.as_str(), base_branch.as_str()),
        ("queued", "acme/web", "trunk")
    );
}

#[tokio::test]
async fn fixing_the_ci_of_a_card_without_a_pull_request_is_refused() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.todo_card().await;

    let response = reqwest::Client::new()
        .post(format!(
            "{}/api/v1/cards/{}/fix-ci",
            fixture.base, card.id.0
        ))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 422);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["code"], "no_pull_request");
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn a_proposed_card_cannot_be_handed_over_and_nothing_is_created() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.proposed_card().await;

    let response = fixture.execute(&card, "acme/web", card.version).await;

    assert_eq!(response.status(), 409);
    assert_eq!(message(response).await, "card_not_executable");
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn a_second_execution_of_the_same_card_is_refused() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.todo_card().await;
    let first = fixture.execute(&card, "acme/web", card.version).await;
    let moved: Value = first.json().await.unwrap();

    let version = i32::try_from(moved["card"]["version"].as_i64().unwrap()).unwrap();
    let second = fixture.execute(&card, "acme/web", version).await;

    assert_eq!(second.status(), 409);
    assert_eq!(message(second).await, "execution_already_active");
    assert_eq!(fixture.runs(card.id).await, 1);
}

#[tokio::test]
async fn without_a_connected_installation_the_answer_is_github_not_connected() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    let card = fixture.todo_card().await;

    let response = fixture.execute(&card, "acme/web", card.version).await;

    assert_eq!(response.status(), 409);
    assert_eq!(message(response).await, "github_not_connected");
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn without_a_github_app_nothing_is_connected_either() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.todo_card().await;

    let response = fixture.execute(&card, "acme/web", card.version).await;

    assert_eq!(response.status(), 409);
    assert_eq!(message(response).await, "github_not_connected");
}

#[tokio::test]
async fn a_repository_outside_the_installation_is_refused() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.todo_card().await;

    let outside = fixture.execute(&card, "acme/secret", card.version).await;
    let malformed = fixture
        .execute(&card, "not-a-repository", card.version)
        .await;

    assert_eq!(outside.status(), 403);
    assert_eq!(message(outside).await, "repository_not_allowed");
    assert_eq!(malformed.status(), 422);
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn a_stale_version_is_a_plain_conflict() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.todo_card().await;

    let response = fixture.execute(&card, "acme/web", card.version + 7).await;

    assert_eq!(response.status(), 409);
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn a_proposed_card_is_refused_before_github_is_asked_anything() {
    let Some(fixture) = fixture_as(Github::Unreachable, None).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.proposed_card().await;

    let response = fixture.execute(&card, "acme/web", card.version).await;

    assert_eq!(response.status(), 409);
    assert_eq!(message(response).await, "card_not_executable");
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn an_agent_is_refused_before_github_is_asked_anything() {
    let Some(fixture) = fixture_as(Github::Fake, Some("matos-agent-executor")).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.todo_card().await;

    let response = fixture.execute(&card, "acme/web", card.version).await;

    assert_eq!(response.status(), 403);
    assert_eq!(fixture.github_calls.load(Ordering::SeqCst), 0);
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn an_unknown_card_is_a_404_before_github_is_asked_anything() {
    let Some(fixture) = fixture_as(Github::Fake, None).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.todo_card().await;
    let unknown = Card {
        id: CardId::new(),
        ..card
    };

    let response = fixture.execute(&unknown, "acme/web", 1).await;

    assert_eq!(response.status(), 404);
    assert_eq!(fixture.github_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_executable_card_reaches_github_after_the_checks() {
    let Some(fixture) = fixture_as(Github::Fake, None).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.todo_card().await;

    let response = fixture.execute(&card, "acme/web", card.version).await;

    assert_eq!(response.status(), 202);
    assert!(fixture.github_calls.load(Ordering::SeqCst) > 0);
}

impl Fixture {
    async fn get_card(&self, card_id: CardId) -> reqwest::Response {
        reqwest::Client::new()
            .get(format!("{}/api/v1/cards/{}", self.base, card_id.0))
            .send()
            .await
            .unwrap()
    }

    async fn comment(&self, card_id: CardId, body: &str) -> reqwest::Response {
        reqwest::Client::new()
            .post(format!("{}/api/v1/cards/{}/comments", self.base, card_id.0))
            .json(&json!({ "body": body }))
            .send()
            .await
            .unwrap()
    }

    async fn stored_comments(&self, card_id: CardId) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM card_comments WHERE card_id = $1")
            .bind(card_id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn commented_events(&self, card_id: CardId) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE partition_key = $1 AND kind = 'card.commented'",
        )
        .bind(card_id.0)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn a_member_reads_a_card_with_its_comments_and_runs() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let card = fixture.todo_card().await;
    fixture.comment(card.id, "Premier").await;
    fixture.comment(card.id, "Second").await;
    let executed = fixture.execute(&card, "acme/web", card.version).await;
    assert_eq!(executed.status(), 202);

    let response = fixture.get_card(card.id).await;

    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["card"]["id"], card.id.0.to_string());
    let bodies: Vec<&str> = body["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|comment| comment["body"].as_str().unwrap())
        .collect();
    assert_eq!(bodies, ["Premier", "Second"]);
    let runs = body["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0]["card_id"], card.id.0.to_string());
    assert_eq!(runs[0]["repository"], "acme/web");
}

#[tokio::test]
async fn a_card_of_another_organization_is_a_404_not_a_403() {
    let Some(mine) = fixture(false).await else {
        return;
    };
    let Some(theirs) = fixture(false).await else {
        return;
    };
    let card = theirs.proposed_card().await;

    let read = mine.get_card(card.id).await;
    let commented = mine.comment(card.id, "Intrus").await;

    assert_eq!(read.status(), 404);
    assert_eq!(commented.status(), 404);
    assert_eq!(theirs.stored_comments(card.id).await, 0);
}

#[tokio::test]
async fn a_human_comment_carries_the_subject_and_no_actor() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let card = fixture.proposed_card().await;

    let response = fixture.comment(card.id, "  À relire  ").await;

    assert_eq!(response.status(), 201);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["body"], "À relire");
    assert_eq!(body["author_subject"], "user-1");
    assert!(body["author_actor"].is_null());
    assert!(body["id"].is_string());
    assert!(body["created_at"].is_string());
    let stored: (String, Option<String>) =
        sqlx::query_as("SELECT author_subject, author_actor FROM card_comments WHERE card_id = $1")
            .bind(card.id.0)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(stored, ("user-1".to_owned(), None));
    assert_eq!(fixture.commented_events(card.id).await, 1);
}

#[tokio::test]
async fn an_empty_or_too_long_comment_is_a_422_and_stores_nothing() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let card = fixture.proposed_card().await;

    let empty = fixture.comment(card.id, "").await;
    let blank = fixture.comment(card.id, " \n\t ").await;
    let too_long = fixture.comment(card.id, &"x".repeat(10_001)).await;
    let longest = fixture.comment(card.id, &"x".repeat(10_000)).await;

    assert_eq!(empty.status(), 422);
    assert_eq!(blank.status(), 422);
    assert_eq!(too_long.status(), 422);
    assert_eq!(longest.status(), 201);
    assert_eq!(fixture.stored_comments(card.id).await, 1);
    assert_eq!(fixture.commented_events(card.id).await, 1);
}

#[tokio::test]
async fn an_agent_cannot_comment_through_the_http_route() {
    let Some(fixture) = fixture_as(Github::Absent, Some("matos-agent-writer")).await else {
        return;
    };
    let card = fixture.proposed_card().await;

    let response = fixture.comment(card.id, "Je suis un agent").await;

    assert_eq!(response.status(), 403);
    assert_eq!(fixture.stored_comments(card.id).await, 0);
    assert_eq!(fixture.commented_events(card.id).await, 0);
}

impl Fixture {
    async fn patch(&self, card_id: CardId, body: Value) -> reqwest::Response {
        reqwest::Client::new()
            .patch(format!("{}/api/v1/cards/{}", self.base, card_id.0))
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn client_in(&self, organization_id: OrganizationId, name: &str) -> Client {
        self.usecase
            .create_client(
                Subject {
                    organization_id,
                    ..self.subject(false)
                },
                CreateClient {
                    name: name.into(),
                    aliases: vec![],
                    notes: String::new(),
                },
            )
            .await
            .unwrap()
    }

    async fn project_in(
        &self,
        organization_id: OrganizationId,
        name: &str,
        client: Option<&Client>,
    ) -> Project {
        self.usecase
            .create_project(
                Subject {
                    organization_id,
                    ..self.subject(false)
                },
                CreateProject {
                    client_id: client.map(|client| client.id),
                    name: name.into(),
                    aliases: vec![],
                    repository: None,
                    description: String::new(),
                },
            )
            .await
            .unwrap()
    }

    async fn foreign_organization(&self) -> OrganizationId {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Other', $3)",
        )
        .bind(id)
        .bind(format!("other-{}", id.simple()))
        .bind(format!("http://idp.test/realms/other-{}", id.simple()))
        .execute(&self.pool)
        .await
        .unwrap();
        OrganizationId(id)
    }

    async fn stored_version(&self, card_id: CardId) -> i32 {
        sqlx::query_scalar("SELECT version FROM cards WHERE id = $1")
            .bind(card_id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn patching_links_a_card_and_null_clears_while_absent_keeps() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let org = fixture.organization.id;
    let acme = fixture.client_in(org, "Acme").await;
    let site = fixture.project_in(org, "Site", Some(&acme)).await;
    let card = fixture.proposed_card().await;

    let response = fixture
        .patch(
            card.id,
            json!({"expected_version": card.version, "client_id": acme.id.0}),
        )
        .await;
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["client"], json!({"id": acme.id.0, "name": "Acme"}));
    assert_eq!(body["project"], Value::Null);
    assert_eq!(body["version"], card.version + 1);

    let response = fixture
        .patch(
            card.id,
            json!({"expected_version": card.version + 1, "project_id": site.id.0}),
        )
        .await;
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["project"], json!({"id": site.id.0, "name": "Site"}));
    assert_eq!(body["client"]["name"], "Acme");

    let refused = fixture
        .patch(
            card.id,
            json!({"expected_version": card.version + 2, "client_id": null}),
        )
        .await;
    assert_eq!(refused.status(), 422);

    let response = fixture
        .patch(
            card.id,
            json!({"expected_version": card.version + 2, "project_id": null}),
        )
        .await;
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["project"], Value::Null);
    assert_eq!(body["client"]["name"], "Acme");

    let response = fixture
        .patch(
            card.id,
            json!({"expected_version": card.version + 3, "client_id": null}),
        )
        .await;
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["client"], Value::Null);
    assert_eq!(body["project"], Value::Null);

    let detail: Value = reqwest::get(format!("{}/api/v1/cards/{}", fixture.base, card.id.0))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(detail["card"]["client"], Value::Null);
}

#[tokio::test]
async fn a_linked_card_shows_its_client_and_project_on_the_board() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let org = fixture.organization.id;
    let acme = fixture.client_in(org, "Acme").await;
    let site = fixture.project_in(org, "Site", Some(&acme)).await;
    let card = fixture.proposed_card().await;
    fixture
        .patch(
            card.id,
            json!({"expected_version": card.version, "project_id": site.id.0}),
        )
        .await;

    let board: Value = reqwest::get(format!("{}/api/v1/cards", fixture.base))
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(board["items"][0]["client"]["name"], "Acme");
    assert_eq!(board["items"][0]["project"]["name"], "Site");
}

#[tokio::test]
async fn a_stale_version_is_a_409_and_changes_nothing() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let acme = fixture.client_in(fixture.organization.id, "Acme").await;
    let card = fixture.proposed_card().await;

    let response = fixture
        .patch(
            card.id,
            json!({"expected_version": card.version + 7, "client_id": acme.id.0}),
        )
        .await;

    assert_eq!(response.status(), 409);
    assert_eq!(fixture.stored_version(card.id).await, card.version);
    let linked: Option<Uuid> = sqlx::query_scalar("SELECT client_id FROM cards WHERE id = $1")
        .bind(card.id.0)
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(linked, None);
}

#[tokio::test]
async fn another_organizations_unknown_or_mismatched_links_are_a_422() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let org = fixture.organization.id;
    let other = fixture.foreign_organization().await;
    let foreign_client = fixture.client_in(other, "Globex").await;
    let foreign_project = fixture
        .project_in(other, "App", Some(&foreign_client))
        .await;
    let acme = fixture.client_in(org, "Acme").await;
    let globex = fixture.client_in(org, "Globex SA").await;
    let site = fixture.project_in(org, "Site", Some(&acme)).await;
    let card = fixture.proposed_card().await;
    let version = card.version;

    for body in [
        json!({"expected_version": version, "client_id": foreign_client.id.0}),
        json!({"expected_version": version, "project_id": foreign_project.id.0}),
        json!({"expected_version": version, "client_id": Uuid::now_v7()}),
        json!({"expected_version": version, "project_id": Uuid::now_v7()}),
        json!({"expected_version": version, "client_id": globex.id.0, "project_id": site.id.0}),
        json!({"expected_version": version}),
    ] {
        let response = fixture.patch(card.id, body.clone()).await;
        assert_eq!(response.status(), 422, "{body}");
    }
    assert_eq!(fixture.stored_version(card.id).await, version);

    let missing = fixture
        .patch(
            CardId::new(),
            json!({"expected_version": 1, "client_id": acme.id.0}),
        )
        .await;
    assert_eq!(missing.status(), 404);
    let foreign_card = fixture
        .usecase
        .create_card(
            Subject {
                organization_id: other,
                ..fixture.subject(false)
            },
            CreateCard {
                title: "Autre".into(),
                description: String::new(),
                provenance: None,
                run_id: None,
                attributes: Default::default(),
            },
        )
        .await
        .unwrap();
    let response = fixture
        .patch(
            foreign_card.id,
            json!({"expected_version": 1, "client_id": acme.id.0}),
        )
        .await;
    assert_eq!(response.status(), 404);
}

#[tokio::test]
async fn an_agent_cannot_link_a_card() {
    let Some(fixture) = fixture_as(Github::Absent, Some("matos-agent-writer")).await else {
        return;
    };
    let acme = fixture.client_in(fixture.organization.id, "Acme").await;
    let card = fixture.proposed_card().await;

    let response = fixture
        .patch(
            card.id,
            json!({"expected_version": card.version, "client_id": acme.id.0}),
        )
        .await;

    assert_eq!(response.status(), 403);
    assert_eq!(fixture.stored_version(card.id).await, card.version);
}

impl Fixture {
    async fn member(&self, subject: &str) {
        self.usecase
            .record_member(matos_core::domain::member::Member {
                organization_id: self.organization.id,
                subject: subject.into(),
                name: subject.to_uppercase(),
                email: None,
                last_seen_at: Utc::now(),
            })
            .await
            .unwrap();
    }

    async fn board(&self, query: &str) -> Value {
        reqwest::get(format!("{}/api/v1/cards{query}", self.base))
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn patching_edits_every_detail_and_absent_keeps_while_null_clears() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    fixture.member("claire").await;
    let card = fixture.proposed_card().await;

    let response = fixture
        .patch(
            card.id,
            json!({
                "expected_version": card.version,
                "title": "  Ajouter un CHANGELOG.md ",
                "description": "À la racine du dépôt",
                "acceptance_criteria": [
                    {"text": " Le fichier existe ", "done": true},
                    {"text": "Le README le cite", "done": false},
                ],
                "priority": "urgent",
                "due_date": "2026-10-31",
                "assignee_subject": "claire",
                "labels": ["Doc", "doc", "ci"],
                "estimate": "xs",
            }),
        )
        .await;
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["title"], "Ajouter un CHANGELOG.md");
    assert_eq!(body["description"], "À la racine du dépôt");
    assert_eq!(
        body["acceptance_criteria"],
        json!([
            {"text": "Le fichier existe", "done": true},
            {"text": "Le README le cite", "done": false},
        ])
    );
    assert_eq!(body["priority"], "urgent");
    assert_eq!(body["due_date"], "2026-10-31");
    assert_eq!(body["assignee_subject"], "claire");
    assert_eq!(body["labels"], json!(["Doc", "ci"]));
    assert_eq!(body["estimate"], "xs");
    assert_eq!(body["version"], card.version + 1);

    let response = fixture
        .patch(
            card.id,
            json!({
                "expected_version": card.version + 1,
                "priority": null,
                "due_date": null,
                "assignee_subject": null,
                "estimate": null,
                "labels": null,
            }),
        )
        .await;
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["priority"], "normal");
    assert_eq!(body["due_date"], Value::Null);
    assert_eq!(body["assignee_subject"], Value::Null);
    assert_eq!(body["estimate"], Value::Null);
    assert_eq!(body["labels"], json!([]));
    assert_eq!(body["title"], "Ajouter un CHANGELOG.md");
    assert_eq!(body["acceptance_criteria"].as_array().unwrap().len(), 2);

    let updated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE partition_key = $1 AND kind = 'card.updated'",
    )
    .bind(card.id.0)
    .fetch_one(&fixture.pool)
    .await
    .unwrap();
    assert_eq!(updated, 2);
}

#[tokio::test]
async fn invalid_details_and_strangers_as_assignee_are_a_422_and_change_nothing() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let card = fixture.proposed_card().await;
    let version = card.version;
    let many = vec![json!({"text": "c", "done": false}); 21];
    let long_label = "é".repeat(31);

    for body in [
        json!({"expected_version": version, "assignee_subject": "inconnu"}),
        json!({"expected_version": version, "title": "  "}),
        json!({"expected_version": version, "title": null}),
        json!({"expected_version": version, "priority": "critique"}),
        json!({"expected_version": version, "estimate": "xxl"}),
        json!({"expected_version": version, "due_date": "vendredi"}),
        json!({"expected_version": version, "labels": ["a,b"]}),
        json!({"expected_version": version, "labels": [long_label]}),
        json!({"expected_version": version, "labels": (0..11).map(|n| format!("l{n}")).collect::<Vec<_>>()}),
        json!({"expected_version": version, "acceptance_criteria": [{"text": " ", "done": false}]}),
        json!({"expected_version": version, "acceptance_criteria": many}),
    ] {
        let response = fixture.patch(card.id, body.clone()).await;
        assert_eq!(response.status(), 422, "{body}");
    }
    assert_eq!(fixture.stored_version(card.id).await, version);
}

#[tokio::test]
async fn a_stale_version_on_a_detail_edit_is_a_409() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let card = fixture.proposed_card().await;
    let ok = fixture
        .patch(
            card.id,
            json!({"expected_version": card.version, "priority": "high"}),
        )
        .await;
    assert_eq!(ok.status(), 200);

    let stale = fixture
        .patch(
            card.id,
            json!({"expected_version": card.version, "priority": "low"}),
        )
        .await;

    assert_eq!(stale.status(), 409);
    let board = fixture.board("").await;
    assert_eq!(board["items"][0]["priority"], "high");
}

#[tokio::test]
async fn an_agent_cannot_edit_a_card_through_the_http_route() {
    let Some(fixture) = fixture_as(Github::Absent, Some("matos-agent-writer")).await else {
        return;
    };
    let card = fixture.proposed_card().await;

    let response = fixture
        .patch(
            card.id,
            json!({"expected_version": card.version, "title": "Détourné"}),
        )
        .await;

    assert_eq!(response.status(), 403);
    assert_eq!(fixture.stored_version(card.id).await, card.version);
}

#[tokio::test]
async fn the_board_filters_by_client_project_priority_assignee_and_label() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let org = fixture.organization.id;
    fixture.member("claire").await;
    let acme = fixture.client_in(org, "Acme").await;
    let site = fixture.project_in(org, "Site", Some(&acme)).await;
    let agent = fixture.agent_in(org, "dev").await;
    let first = fixture.proposed_card().await;
    let second = fixture.proposed_card().await;
    fixture
        .patch(
            first.id,
            json!({
                "expected_version": first.version,
                "project_id": site.id.0,
                "priority": "high",
                "assignee_subject": "claire",
                "labels": ["Infra"],
                "assignee_agent_id": agent.id.0,
            }),
        )
        .await;

    let ids = |board: Value| -> Vec<String> {
        board["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let first_id = first.id.0.to_string();

    assert_eq!(ids(fixture.board("").await).len(), 2);
    for query in [
        format!("?client_id={}", acme.id.0),
        format!("?project_id={}", site.id.0),
        "?priority=high".to_owned(),
        "?assignee=claire".to_owned(),
        "?label=infra".to_owned(),
        format!("?priority=high&label=INFRA&project_id={}", site.id.0),
        format!("?assignee_agent_id={}", agent.id.0),
        format!("?column=proposed&assignee_agent_id={}", agent.id.0),
    ] {
        assert_eq!(
            ids(fixture.board(&query).await),
            std::slice::from_ref(&first_id),
            "{query}"
        );
    }
    for query in [
        "?priority=low".to_owned(),
        "?assignee=personne".to_owned(),
        "?label=autre".to_owned(),
        "?column=todo".to_owned(),
        "?status=done".to_owned(),
        format!("?assignee_agent_id={}", Uuid::now_v7()),
    ] {
        assert!(ids(fixture.board(&query).await).is_empty(), "{query}");
    }
    for query in [
        "?column=proposed",
        "?status=proposed",
        "?status=proposed&column=proposed",
    ] {
        assert_eq!(ids(fixture.board(query).await).len(), 2, "{query}");
    }
    assert!(second.id.0.to_string() != first_id);
    for query in [
        "?priority=critique",
        "?column=nulle-part",
        "?column=todo&status=done",
    ] {
        let response = reqwest::get(format!("{}/api/v1/cards{query}", fixture.base))
            .await
            .unwrap();
        assert_eq!(response.status(), 422, "{query}");
    }
}

impl Fixture {
    async fn project(&self) -> Project {
        self.project_in(self.organization.id, "Site vitrine", None)
            .await
    }

    async fn launch(&self, project: &Project, body: Value) -> reqwest::Response {
        reqwest::Client::new()
            .post(format!(
                "{}/api/v1/projects/{}/worksites",
                self.base, project.id.0
            ))
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn worksites(&self, project: &Project) -> Value {
        reqwest::Client::new()
            .get(format!(
                "{}/api/v1/projects/{}/worksites",
                self.base, project.id.0
            ))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn prompts_and_issues_open_one_worksite_each_in_one_call() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let project = fixture.project().await;

    let response = fixture
        .launch(
            &project,
            json!({
                "repository": "acme/web",
                "prompts": ["Ajouter un CHANGELOG\n\nÀ la racine"],
                "issues": [9, 7, 7],
            }),
        )
        .await;

    assert_eq!(response.status(), 202);
    let body: Value = response.json().await.unwrap();
    let worksites = body["worksites"].as_array().unwrap();
    assert_eq!(worksites.len(), 3);
    for worksite in worksites {
        assert_eq!(worksite["card"]["column"], "in_progress");
        assert_eq!(worksite["card"]["project"]["id"], project.id.0.to_string());
    }
    let titles: Vec<_> = worksites
        .iter()
        .map(|worksite| worksite["card"]["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        ["Ajouter un CHANGELOG", "Crash on empty input", "Dark mode"]
    );

    let listed = fixture.worksites(&project).await;
    let items = listed["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert!(items.iter().all(|item| item["run_status"] == "queued"));
    assert!(items.iter().all(|item| item["repository"] == "acme/web"));
    let numbers: Vec<_> = items
        .iter()
        .filter_map(|item| item["issue_number"].as_u64())
        .collect();
    assert_eq!(numbers.len(), 2);
    assert!(numbers.contains(&7) && numbers.contains(&9));
}

#[tokio::test]
async fn an_issue_becomes_a_card_once() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let project = fixture.project().await;
    let first = fixture
        .launch(&project, json!({"repository": "acme/web", "issues": [7]}))
        .await;
    assert_eq!(first.status(), 202);

    let again = fixture
        .launch(
            &project,
            json!({"repository": "acme/web", "prompts": ["Autre chose"], "issues": [7]}),
        )
        .await;

    assert_eq!(again.status(), 409);
    assert_eq!(message(again).await, "issue_already_imported");
    let listed = fixture.worksites(&project).await;
    assert_eq!(
        listed["items"].as_array().unwrap().len(),
        1,
        "the batch rolled back"
    );
}

#[tokio::test]
async fn a_closed_issue_or_a_foreign_repository_opens_nothing() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let project = fixture.project().await;

    let closed = fixture
        .launch(&project, json!({"repository": "acme/web", "issues": [8]}))
        .await;
    assert_eq!(closed.status(), 422, "a pull request is not an issue");

    let outside = fixture
        .launch(
            &project,
            json!({"repository": "acme/other", "prompts": ["x"]}),
        )
        .await;
    assert_eq!(outside.status(), 403);
    assert_eq!(message(outside).await, "repository_not_allowed");

    assert!(
        fixture.worksites(&project).await["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn an_empty_or_oversized_launch_is_refused() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let project = fixture.project().await;

    let nothing = fixture
        .launch(&project, json!({"repository": "acme/web"}))
        .await;
    assert_eq!(nothing.status(), 422);

    let blank = fixture
        .launch(
            &project,
            json!({"repository": "acme/web", "prompts": ["  "]}),
        )
        .await;
    assert_eq!(blank.status(), 422);

    let too_many: Vec<String> = (0..21).map(|n| format!("prompt {n}")).collect();
    let many = fixture
        .launch(
            &project,
            json!({"repository": "acme/web", "prompts": too_many}),
        )
        .await;
    assert_eq!(many.status(), 422);
}

#[tokio::test]
async fn without_a_github_installation_nothing_is_opened() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    let project = fixture.project().await;

    let response = fixture
        .launch(
            &project,
            json!({"repository": "acme/web", "prompts": ["x"]}),
        )
        .await;

    assert_eq!(response.status(), 409);
    assert_eq!(message(response).await, "github_not_connected");
}

#[tokio::test]
async fn a_project_of_another_organization_is_not_found() {
    let Some(fixture) = fixture(true).await else {
        return;
    };
    fixture.connect().await;
    let foreign = fixture.foreign_organization().await;
    let project = fixture.project_in(foreign, "Ailleurs", None).await;

    let listed = reqwest::Client::new()
        .get(format!(
            "{}/api/v1/projects/{}/worksites",
            fixture.base, project.id.0
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(listed.status(), 404);

    let launched = fixture
        .launch(
            &project,
            json!({"repository": "acme/web", "prompts": ["x"]}),
        )
        .await;
    assert_eq!(launched.status(), 404);
}

impl Fixture {
    async fn create(&self, body: Value) -> reqwest::Response {
        reqwest::Client::new()
            .post(format!("{}/api/v1/cards", self.base))
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn created(&self, body: Value) -> Value {
        let response = self.create(body).await;
        assert_eq!(response.status(), 201);
        response.json().await.unwrap()
    }

    async fn agent_in(&self, organization_id: OrganizationId, slug: &str) -> CrewAgent {
        self.usecase
            .create_crew_agent(
                Subject {
                    organization_id,
                    ..self.subject(true)
                },
                CreateAgent {
                    slug: slug.into(),
                    name: slug.into(),
                    role: String::new(),
                    description: String::new(),
                    model: String::new(),
                    hue: 0,
                    reports_to: None,
                    instructions: String::new(),
                    connector_grants: vec![],
                    repository_grants: vec![],
                },
            )
            .await
            .unwrap()
    }

    async fn stored_cards(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM cards WHERE organization_id = $1")
            .bind(self.organization.id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_member_creates_a_card_straight_in_todo_with_its_links_and_agent() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let client = fixture.client_in(fixture.organization.id, "Acme").await;
    let project = fixture
        .project_in(fixture.organization.id, "Site", Some(&client))
        .await;
    let agent = fixture.agent_in(fixture.organization.id, "dev").await;

    let card = fixture
        .created(json!({
            "title": " Refaire la home ",
            "description": "Maquette Figma",
            "project_id": project.id.0,
            "client_id": client.id.0,
            "priority": "high",
            "assignee_agent_id": agent.id.0,
        }))
        .await;

    assert_eq!(card["title"], "Refaire la home");
    assert_eq!(card["description"], "Maquette Figma");
    assert_eq!(card["column"], "todo");
    assert_eq!(card["priority"], "high");
    assert_eq!(card["assignee_agent_id"], json!(agent.id.0));
    assert_eq!(card["parent_id"], Value::Null);
    assert_eq!(card["client"]["name"], "Acme");
    assert_eq!(card["project"]["name"], "Site");
    assert_eq!(card["created_by_subject"], "user-1");
    assert_eq!(card["created_by_agent"], Value::Null);
}

#[tokio::test]
async fn a_minimal_card_defaults_to_normal_priority_and_no_relations() {
    let Some(fixture) = fixture(false).await else {
        return;
    };

    let card = fixture.created(json!({"title": "Appeler Acme"})).await;

    assert_eq!(card["column"], "todo");
    assert_eq!(card["priority"], "normal");
    assert_eq!(card["description"], "");
    assert_eq!(card["assignee_agent_id"], Value::Null);
    assert_eq!(card["parent_id"], Value::Null);
}

#[tokio::test]
async fn subtasks_nest_to_three_levels_and_no_further() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let root = fixture.created(json!({"title": "Racine"})).await;
    let child = fixture
        .created(json!({"title": "Enfant", "parent_id": root["id"]}))
        .await;
    let grandchild = fixture
        .created(json!({"title": "Petit-enfant", "parent_id": child["id"]}))
        .await;
    assert_eq!(child["parent_id"], root["id"]);
    assert_eq!(grandchild["parent_id"], child["id"]);
    let before = fixture.stored_cards().await;

    let too_deep = fixture
        .create(json!({"title": "Arrière-petit-enfant", "parent_id": grandchild["id"]}))
        .await;

    assert_eq!(too_deep.status(), 422);
    assert_eq!(fixture.stored_cards().await, before);
}

#[tokio::test]
async fn an_unknown_foreign_or_archived_relation_is_a_422_and_creates_nothing() {
    let Some(mine) = fixture(false).await else {
        return;
    };
    let Some(theirs) = fixture(false).await else {
        return;
    };
    let foreign_card = theirs.created(json!({"title": "Ailleurs"})).await;
    let foreign_agent = theirs.agent_in(theirs.organization.id, "dev").await;
    let archived = mine.agent_in(mine.organization.id, "old").await;
    mine.usecase
        .update_crew_agent(
            Subject {
                is_admin: true,
                ..mine.subject(false)
            },
            archived.id,
            UpdateAgent {
                archived: Some(true),
                ..UpdateAgent::default()
            },
        )
        .await
        .unwrap();

    for body in [
        json!({"title": "x", "parent_id": Uuid::now_v7()}),
        json!({"title": "x", "parent_id": foreign_card["id"]}),
        json!({"title": "x", "assignee_agent_id": Uuid::now_v7()}),
        json!({"title": "x", "assignee_agent_id": foreign_agent.id.0}),
        json!({"title": "x", "assignee_agent_id": archived.id.0}),
        json!({"title": "x", "project_id": Uuid::now_v7()}),
        json!({"title": "  "}),
    ] {
        let response = mine.create(body.clone()).await;
        assert_eq!(response.status(), 422, "{body}");
    }
    assert_eq!(mine.stored_cards().await, 0);
}

#[tokio::test]
async fn an_agent_cannot_create_a_card_through_the_http_route() {
    let Some(fixture) = fixture_as(Github::Absent, Some("matos-agent-writer")).await else {
        return;
    };

    let response = fixture.create(json!({"title": "Détourné"})).await;

    assert_eq!(response.status(), 403);
    assert_eq!(fixture.stored_cards().await, 0);
}

#[tokio::test]
async fn patching_sets_and_clears_the_agent_and_the_parent_and_refuses_loops() {
    let Some(fixture) = fixture(false).await else {
        return;
    };
    let agent = fixture.agent_in(fixture.organization.id, "dev").await;
    let parent = fixture.created(json!({"title": "Parent"})).await;
    let child = fixture.created(json!({"title": "Enfant"})).await;
    let child_id = CardId(child["id"].as_str().unwrap().parse().unwrap());
    let parent_id = CardId(parent["id"].as_str().unwrap().parse().unwrap());

    let response = fixture
        .patch(
            child_id,
            json!({
                "expected_version": child["version"],
                "parent_id": parent["id"],
                "assignee_agent_id": agent.id.0,
            }),
        )
        .await;
    assert_eq!(response.status(), 200);
    let patched: Value = response.json().await.unwrap();
    assert_eq!(patched["parent_id"], parent["id"]);
    assert_eq!(patched["assignee_agent_id"], json!(agent.id.0));
    assert_eq!(patched["title"], "Enfant");

    let looped = fixture
        .patch(
            parent_id,
            json!({"expected_version": parent["version"], "parent_id": child["id"]}),
        )
        .await;
    assert_eq!(looped.status(), 422);
    let own = fixture
        .patch(
            parent_id,
            json!({"expected_version": parent["version"], "parent_id": parent["id"]}),
        )
        .await;
    assert_eq!(own.status(), 422);
    let unknown = fixture
        .patch(
            child_id,
            json!({"expected_version": patched["version"], "assignee_agent_id": Uuid::now_v7()}),
        )
        .await;
    assert_eq!(unknown.status(), 422);

    let cleared = fixture
        .patch(
            child_id,
            json!({
                "expected_version": patched["version"],
                "parent_id": null,
                "assignee_agent_id": null,
            }),
        )
        .await;
    assert_eq!(cleared.status(), 200);
    let cleared: Value = cleared.json().await.unwrap();
    assert_eq!(cleared["parent_id"], Value::Null);
    assert_eq!(cleared["assignee_agent_id"], Value::Null);
}
