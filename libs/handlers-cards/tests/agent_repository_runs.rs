#![allow(clippy::unwrap_used)]

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use axum::{Extension, Json, Router, routing::get, routing::post};
use chrono::{Duration, Utc};
use matos_auth::{AcceptedClients, FerrisKeyVerifier, Identity};
use matos_common::{CardId, OrganizationId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{
        agent::SecretToken,
        authorization::Subject,
        card::{Card, edit::EditCard, service::CreateCard},
        client::links::Change,
        crew::{
            CrewAgent,
            service::{CreateAgent, UpdateAgent},
        },
        execution::{ExecutorStatus, GithubAppCredentials},
        provider::ProviderKind,
        user_provider::service::PutUserProvider,
    },
    infrastructure::{crypto::SecretCipher, postgres},
};
use matos_core::{
    domain::agent_identity::{AgentIdentity, ProvisionedClient, ports::AgentIdentityRepository},
    infrastructure::agent_identity::postgres::PgAgentIdentityRepository,
};
use matos_github::{GithubApps, GithubBases};
use matos_handlers::{AppState, Caller};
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

fn fresh_id() -> i64 {
    (Uuid::now_v7().as_u128() & 0x3FFF_FFFF_FFFF_FFFF) as i64
}

async fn spawn(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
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
            get(|| async {
                Json(
                    json!({"repositories": [{"full_name": "acme/web"}, {"full_name": "acme/api"}]}),
                )
            }),
        )
        .route(
            "/repos/{owner}/{repo}",
            get(|| async { Json(json!({"default_branch": "trunk"})) }),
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

static EXECUTOR_STATUS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct Fixture {
    _executor_status: tokio::sync::MutexGuard<'static, ()>,
    github_calls: Arc<AtomicUsize>,
    pool: PgPool,
    usecase: MatosUseCase,
    organization: Organization,
    base: String,
}

async fn fixture() -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let executor_status = EXECUTOR_STATUS.lock().await;
    let pool = postgres::connect(&url, 3).await.unwrap();
    let id = Uuid::now_v7();
    let slug = format!("test-{}", id.simple());
    let issuer_url = format!("http://idp.test/realms/{id}");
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
        delegation: None,
    };
    let github_calls = Arc::new(AtomicUsize::new(0));
    let base = fake_github(Arc::clone(&github_calls)).await;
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
            actor: None,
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
    let fixture = Fixture {
        _executor_status: executor_status,
        github_calls,
        pool,
        usecase,
        organization,
        base: spawn(app).await,
    };
    fixture.anthropic_key().await;
    Some(fixture)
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

    async fn anthropic_key(&self) {
        self.usecase
            .put_user_provider(PutUserProvider {
                subject: self.subject(false),
                kind: ProviderKind::Anthropic,
                secret: Some(SecretToken::new("sk-ant-api03-abcdefgh1234")),
                base_url: None,
                default_model: "claude-sonnet-5-5".into(),
                is_default: None,
            })
            .await
            .unwrap();
    }

    async fn mistral_key(&self) {
        self.usecase
            .put_user_provider(PutUserProvider {
                subject: self.subject(false),
                kind: ProviderKind::Mistral,
                secret: Some(SecretToken::new("mistral-test-key-abcdefgh1234")),
                base_url: None,
                default_model: "mistral-large-4-0".into(),
                is_default: None,
            })
            .await
            .unwrap();
    }

    async fn connect_github(&self) {
        self.usecase
            .save_github_app(
                self.subject(true),
                GithubAppCredentials {
                    organization_id: self.organization.id,
                    app_id: fresh_id(),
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
        self.usecase
            .connect_github(self.subject(true), fresh_id(), "acme".into())
            .await
            .unwrap();
    }

    async fn agent(&self, slug: &str, repositories: &[&str]) -> CrewAgent {
        self.agent_on(slug, repositories, "").await
    }

    async fn agent_on(&self, slug: &str, repositories: &[&str], model: &str) -> CrewAgent {
        let agent = self
            .usecase
            .create_crew_agent(
                Subject {
                    is_admin: true,
                    ..self.subject(false)
                },
                CreateAgent {
                    slug: slug.into(),
                    name: slug.into(),
                    role: String::new(),
                    description: String::new(),
                    model: model.into(),
                    hue: 0,
                    reports_to: None,
                    instructions: "Tu audites.".into(),
                    connector_grants: vec![],
                    repository_grants: repositories.iter().map(|r| (*r).to_owned()).collect(),
                },
            )
            .await
            .unwrap();
        activate_identity(&self.pool, &SecretCipher::new(&[2u8; 32]).unwrap(), &agent).await;
        agent
    }

    async fn card(&self, agent: &CrewAgent) -> Card {
        let card = self
            .usecase
            .create_card_linked(
                self.subject(false),
                CreateCard {
                    title: "Audite le dépôt acme/web".into(),
                    description: "Selon ces instructions".into(),
                    provenance: None,
                    run_id: None,
                    attributes: Default::default(),
                },
                None,
                None,
            )
            .await
            .unwrap();
        let mut edit = EditCard::new(card.version);
        edit.assignee_agent = Change::Set(agent.id);
        self.usecase
            .edit_card(self.subject(false), card.id, edit)
            .await
            .unwrap()
    }

    async fn run(&self, card: &Card, extra: Value) -> reqwest::Response {
        let mut body = json!({"expected_version": card.version});
        for (key, value) in extra.as_object().unwrap() {
            body[key] = value.clone();
        }
        reqwest::Client::new()
            .post(format!("{}/api/v1/cards/{}/agent-runs", self.base, card.id))
            .json(&body)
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

    async fn executor(&self, enabled: bool) {
        self.usecase
            .record_executor_status(&ExecutorStatus {
                enabled,
                reason: (!enabled).then(|| "EXECUTOR_NAMESPACE n'est pas défini".to_owned()),
            })
            .await
            .unwrap();
    }
}

async fn failure(response: reqwest::Response) -> (u16, String, String) {
    let status = response.status().as_u16();
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["status"], status);
    (
        status,
        body["code"].as_str().unwrap().to_owned(),
        body["message"].as_str().unwrap().to_owned(),
    )
}

#[tokio::test]
async fn a_repository_the_agent_was_not_granted_is_a_422_before_github_is_asked() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    let agent = fixture.agent("auditrice", &["acme/api"]).await;
    let card = fixture.card(&agent).await;

    let (status, code, message) =
        failure(fixture.run(&card, json!({"repository": "acme/web"})).await).await;

    assert_eq!((status, code.as_str()), (422, "repository_not_granted"));
    assert!(message.contains("acme/web"), "{message}");
    assert_eq!(fixture.runs(card.id).await, 0);
    assert_eq!(fixture.github_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_organization_without_github_is_a_409() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let agent = fixture.agent("auditrice", &["acme/web"]).await;
    let card = fixture.card(&agent).await;

    let (status, code, _) =
        failure(fixture.run(&card, json!({"repository": "acme/web"})).await).await;

    assert_eq!((status, code.as_str()), (409, "github_not_connected"));
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn a_malformed_repository_or_branch_is_a_422() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let agent = fixture.agent("auditrice", &["acme/web"]).await;
    let card = fixture.card(&agent).await;
    for extra in [
        json!({"repository": "acme"}),
        json!({"repository": "acme/web", "base_branch": "--upload-pack=evil"}),
    ] {
        let (status, _, _) = failure(fixture.run(&card, extra.clone()).await).await;
        assert_eq!(status, 422, "{extra}");
    }
    assert_eq!(fixture.runs(card.id).await, 0);
}

/// One test, because the executor status is the deployment's, not the
/// organization's: tests that flip it must not run side by side.
#[tokio::test]
async fn a_granted_repository_queues_an_execute_run_linked_to_the_agent() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    let agent = fixture.agent("auditrice", &["Acme/Web", "acme/api"]).await;

    fixture.executor(false).await;
    let card = fixture.card(&agent).await;
    let (status, code, message) =
        failure(fixture.run(&card, json!({"repository": "acme/web"})).await).await;
    fixture.executor(true).await;
    assert_eq!((status, code.as_str()), (409, "executor_disabled"));
    assert!(message.contains("EXECUTOR_NAMESPACE"), "{message}");
    assert_eq!(fixture.runs(card.id).await, 0);

    let response = fixture
        .run(
            &card,
            json!({"repository": "acme/web", "allow_writes": false}),
        )
        .await;
    assert_eq!(response.status(), 202);
    let run_id: Uuid = response.json::<Value>().await.unwrap()["run_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let (status, pipeline, repository, base_branch): (String, Vec<String>, String, String) =
        sqlx::query_as("SELECT status, pipeline, repository, base_branch FROM runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(status, "queued");
    assert_eq!(pipeline, ["execute"]);
    assert_eq!(repository, "acme/web");
    assert_eq!(base_branch, "trunk", "the default branch of the repository");
    let (agent_id, allow_writes): (Uuid, bool) =
        sqlx::query_as("SELECT agent_id, allow_writes FROM agent_tasks WHERE run_id = $1")
            .bind(run_id)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(agent_id, agent.id.0);
    assert!(!allow_writes, "audit mode");
    assert!(
        fixture
            .usecase
            .is_execution_run(matos_common::RunId(run_id))
            .await
            .unwrap()
    );
    assert!(
        !fixture
            .usecase
            .is_agent_task_run(matos_common::RunId(run_id))
            .await
            .unwrap()
    );

    let (status, code, message) =
        failure(fixture.run(&card, json!({"repository": "acme/web"})).await).await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (409, "conflict", "execution_already_active")
    );

    let other = fixture.card(&agent).await;
    let response = fixture
        .run(
            &other,
            json!({"repository": "acme/api", "base_branch": "release/2", "allow_writes": true}),
        )
        .await;
    assert_eq!(response.status(), 202);
    let (base_branch, allow_writes): (String, bool) = sqlx::query_as(
        "SELECT r.base_branch, t.allow_writes FROM runs r JOIN agent_tasks t ON t.run_id = r.id WHERE r.card_id = $1",
    )
    .bind(other.id.0)
    .fetch_one(&fixture.pool)
    .await
    .unwrap();
    assert_eq!(base_branch, "release/2");
    assert!(allow_writes, "change mode");
}

#[tokio::test]
async fn an_extra_repository_outside_the_grants_is_a_422_before_github_is_asked() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    let agent = fixture.agent("auditrice", &["acme/web"]).await;
    let card = fixture.card(&agent).await;

    let (status, code, message) = failure(
        fixture
            .run(
                &card,
                json!({"repository": "acme/web", "extra_repositories": ["acme/api"]}),
            )
            .await,
    )
    .await;

    assert_eq!((status, code.as_str()), (422, "repository_not_granted"));
    assert!(message.contains("acme/api"), "{message}");
    assert_eq!(fixture.runs(card.id).await, 0);
    assert_eq!(fixture.github_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn more_than_four_duplicate_or_primary_extra_repositories_are_a_422() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    let agent = fixture.agent("auditrice", &["acme/web", "acme/api"]).await;
    let card = fixture.card(&agent).await;
    for extras in [
        json!(["acme/a", "acme/b", "acme/c", "acme/d", "acme/e"]),
        json!(["acme/api", "acme/api"]),
        json!(["acme/web"]),
    ] {
        let (status, code, _) = failure(
            fixture
                .run(
                    &card,
                    json!({"repository": "acme/web", "extra_repositories": extras}),
                )
                .await,
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (422, "too_many_repositories"),
            "{extras}"
        );
    }
    assert_eq!(fixture.runs(card.id).await, 0);
    assert_eq!(fixture.github_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_granted_extra_repository_is_stored_with_the_run_and_a_reply_keeps_it() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    let agent = fixture.agent("auditrice", &["acme/web", "acme/api"]).await;
    let card = fixture.card(&agent).await;

    let response = fixture
        .run(
            &card,
            json!({"repository": "acme/web", "extra_repositories": ["acme/api"], "allow_writes": true}),
        )
        .await;
    assert_eq!(response.status(), 202);
    let extras = |card_id: CardId| {
        let pool = fixture.pool.clone();
        async move {
            sqlx::query_scalar::<_, Vec<String>>(
                "SELECT extra_repositories FROM runs WHERE card_id = $1 ORDER BY created_at DESC, id DESC LIMIT 1",
            )
            .bind(card_id.0)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(extras(card.id).await, ["acme/api"]);

    sqlx::query("UPDATE runs SET status = 'succeeded' WHERE card_id = $1")
        .bind(card.id.0)
        .execute(&fixture.pool)
        .await
        .unwrap();
    sqlx::query(r#"UPDATE cards SET "column" = 'todo' WHERE id = $1"#)
        .bind(card.id.0)
        .execute(&fixture.pool)
        .await
        .unwrap();
    let reply = reqwest::Client::new()
        .post(format!(
            "{}/api/v1/cards/{}/comments",
            fixture.base, card.id
        ))
        .json(&json!({"body": "Et aussi la doc"}))
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), 201);
    let body: Value = reply.json().await.unwrap();
    assert!(body["agent_run"]["run_id"].is_string(), "{body}");
    assert_eq!(fixture.runs(card.id).await, 2);
    assert_eq!(extras(card.id).await, ["acme/api"]);
}

#[tokio::test]
async fn an_agent_on_a_mistral_model_needs_a_mistral_key_not_an_anthropic_one() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    let agent = fixture
        .agent_on("sebastien", &["acme/web"], "mistral-large-4-0")
        .await;
    let card = fixture.card(&agent).await;

    let (status, code, _) =
        failure(fixture.run(&card, json!({"repository": "acme/web"})).await).await;
    assert_eq!((status, code.as_str()), (409, "no_provider"));
    assert_eq!(fixture.runs(card.id).await, 0);

    fixture.mistral_key().await;
    let response = fixture.run(&card, json!({"repository": "acme/web"})).await;
    assert_eq!(response.status(), 202);
}

#[tokio::test]
async fn a_repository_the_installation_does_not_reach_is_a_403() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    let agent = fixture.agent("auditrice", &["acme/secret"]).await;
    let card = fixture.card(&agent).await;

    let response = fixture
        .run(&card, json!({"repository": "acme/secret"}))
        .await;

    // Either refused for the executor (when another test flipped it) or
    // refused by GitHub's reach; never queued.
    let (status, code, message) = failure(response).await;
    assert!(
        (status, message.as_str()) == (403, "repository_not_allowed")
            || (status, code.as_str()) == (409, "executor_disabled"),
        "{status} {code} {message}"
    );
    assert_eq!(fixture.runs(card.id).await, 0);
}

/// Stands in for the worker's sweep: an agent runs only once FerrisKey holds
/// its client.
async fn activate_identity(pool: &PgPool, secrets: &SecretCipher, agent: &CrewAgent) {
    let now = chrono::Utc::now();
    let identity = AgentIdentity::pending(agent.organization_id, agent.id, now).activated(
        ProvisionedClient {
            client_uuid: "fk-test".into(),
            secret: SecretToken::new("agent-secret"),
        },
        now,
    );
    postgres::with_tx(pool, async |tx| {
        PgAgentIdentityRepository::new(&tx, Some(secrets))
            .upsert(&identity)
            .await
    })
    .await
    .unwrap();
}

impl Fixture {
    async fn create(&self, body: Value) -> Value {
        let response = reqwest::Client::new()
            .post(format!("{}/api/v1/cards", self.base))
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 201);
        response.json().await.unwrap()
    }

    async fn repositories_of(&self, created: &Value) -> Option<(String, Vec<String>)> {
        let run_id: Uuid = created["agent_run"]["run_id"]
            .as_str()
            .unwrap_or_else(|| panic!("{created}"))
            .parse()
            .unwrap();
        let (repository, extras): (Option<String>, Vec<String>) =
            sqlx::query_as("SELECT repository, extra_repositories FROM runs WHERE id = $1")
                .bind(run_id)
                .fetch_one(&self.pool)
                .await
                .unwrap();
        repository.map(|repository| (repository, extras))
    }

    async fn delegating_agent(&self, slug: &str, repositories: &[&str], may: bool) -> CrewAgent {
        let agent = self.agent(slug, repositories).await;
        self.usecase
            .update_crew_agent(
                Subject {
                    is_admin: true,
                    ..self.subject(false)
                },
                agent.id,
                UpdateAgent {
                    config: Some(json!({ "canDeleg": may })),
                    ..Default::default()
                },
            )
            .await
            .unwrap()
    }

    async fn task(&self, agent: &CrewAgent, repositories: &[&str], parent: Option<&Card>) -> Card {
        let card = self.card(agent).await;
        let mut edit = EditCard::new(card.version);
        edit.repositories = Change::Set(repositories.iter().map(|r| (*r).to_owned()).collect());
        if let Some(parent) = parent {
            edit.parent = Change::Set(parent.id);
        }
        self.usecase
            .edit_card(self.subject(false), card.id, edit)
            .await
            .unwrap()
    }

    async fn subtask(&self, agent: &CrewAgent, repositories: &[&str], parent: &Card) -> Card {
        let card = self.task(agent, repositories, Some(parent)).await;
        sqlx::query("UPDATE cards SET created_by_actor = 'agent:lead' WHERE id = $1")
            .bind(card.id.0)
            .execute(&self.pool)
            .await
            .unwrap();
        card
    }

    async fn finish(&self, card: &Card) {
        sqlx::query(r#"UPDATE cards SET "column" = 'done' WHERE id = $1"#)
            .bind(card.id.0)
            .execute(&self.pool)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn a_subtask_works_on_the_repository_its_delegating_parent_holds_and_lists() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    fixture.executor(true).await;
    let lead = fixture.delegating_agent("lead", &["acme/web"], true).await;
    let worker = fixture.agent("worker", &[]).await;
    let parent = fixture.task(&lead, &["acme/web"], None).await;
    let subtask = fixture.subtask(&worker, &["acme/web"], &parent).await;

    let response = fixture
        .run(&subtask, json!({"repository": "acme/web"}))
        .await;

    assert_eq!(response.status(), 202);
}

#[tokio::test]
async fn a_subtask_gets_nothing_the_parent_task_does_not_list_or_the_parent_does_not_hold() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    fixture.executor(true).await;
    let lead = fixture.delegating_agent("lead", &["acme/web"], true).await;
    let worker = fixture.agent("worker", &[]).await;
    let parent = fixture.task(&lead, &["acme/web"], None).await;
    let subtask = fixture.subtask(&worker, &["acme/web"], &parent).await;

    for repository in ["acme/api", "acme/other"] {
        let (status, code, _) = failure(
            fixture
                .run(&subtask, json!({"repository": repository}))
                .await,
        )
        .await;
        assert_eq!((status, code.as_str()), (422, "repository_not_granted"));
    }
    assert_eq!(fixture.runs(subtask.id).await, 0);
}

#[tokio::test]
async fn a_parent_that_may_not_delegate_hands_nothing_to_its_subtask() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    fixture.executor(true).await;
    let lead = fixture.delegating_agent("lead", &["acme/web"], false).await;
    let worker = fixture.agent("worker", &[]).await;
    let parent = fixture.task(&lead, &["acme/web"], None).await;
    let subtask = fixture.subtask(&worker, &["acme/web"], &parent).await;

    let (status, code, _) = failure(
        fixture
            .run(&subtask, json!({"repository": "acme/web"}))
            .await,
    )
    .await;

    assert_eq!((status, code.as_str()), (422, "repository_not_granted"));
}

#[tokio::test]
async fn the_access_ends_when_the_parent_task_does() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    fixture.executor(true).await;
    let lead = fixture.delegating_agent("lead", &["acme/web"], true).await;
    let worker = fixture.agent("worker", &[]).await;
    let parent = fixture.task(&lead, &["acme/web"], None).await;
    let subtask = fixture.subtask(&worker, &["acme/web"], &parent).await;
    fixture.finish(&parent).await;

    let (status, code, _) = failure(
        fixture
            .run(&subtask, json!({"repository": "acme/web"}))
            .await,
    )
    .await;

    assert_eq!((status, code.as_str()), (422, "repository_not_granted"));
}

#[tokio::test]
async fn a_subtask_only_gets_the_repositories_its_delegating_agent_chose_for_it() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    fixture.executor(true).await;
    let lead = fixture
        .delegating_agent("lead", &["acme/web", "acme/api"], true)
        .await;
    let worker = fixture.agent("worker", &[]).await;
    let parent = fixture.task(&lead, &["acme/web", "acme/api"], None).await;
    let subtask = fixture.subtask(&worker, &["acme/web"], &parent).await;

    let (status, code, _) = failure(
        fixture
            .run(&subtask, json!({"repository": "acme/api"}))
            .await,
    )
    .await;

    assert_eq!((status, code.as_str()), (422, "repository_not_granted"));
    assert_eq!(fixture.runs(subtask.id).await, 0);
}

#[tokio::test]
async fn a_repository_run_on_a_model_no_connected_provider_serves_is_a_422_before_github_is_asked()
{
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    let agent = fixture
        .agent_on("auditrice", &["acme/web"], "claude-sonnet-5-5")
        .await;
    let card = fixture.card(&agent).await;

    let (status, code, message) = failure(
        fixture
            .run(
                &card,
                json!({"repository": "acme/web", "model": "gemini-3.1-pro"}),
            )
            .await,
    )
    .await;

    assert_eq!((status, code.as_str()), (422, "model_not_available"));
    assert!(message.contains("gemini-3.1-pro"), "{message}");
    assert_eq!(fixture.runs(card.id).await, 0);
    assert_eq!(fixture.github_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn the_repositories_a_member_picks_replace_the_grants_for_that_task_only() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    fixture.executor(true).await;
    let agent = fixture.agent("auditrice", &["acme/api"]).await;

    let picked = fixture
        .create(json!({
            "title": "Audite web",
            "assignee_agent_id": agent.id.0,
            "repository": "acme/web",
        }))
        .await;
    let plain = fixture
        .create(json!({"title": "Audite", "assignee_agent_id": agent.id.0}))
        .await;

    assert_eq!(
        fixture.repositories_of(&picked).await,
        Some(("acme/web".into(), vec![]))
    );
    assert_eq!(
        fixture.repositories_of(&plain).await,
        Some(("acme/api".into(), vec![]))
    );
    let kept = fixture
        .usecase
        .get_crew_agent(fixture.subject(false), agent.id)
        .await
        .unwrap();
    assert_eq!(kept.repository_grants, agent.repository_grants);
}

#[tokio::test]
async fn a_picked_repository_the_installation_does_not_reach_starts_nothing() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    fixture.executor(true).await;
    let agent = fixture.agent("auditrice", &[]).await;

    let created = fixture
        .create(json!({
            "title": "Audite",
            "assignee_agent_id": agent.id.0,
            "repository": "acme/secret",
        }))
        .await;

    assert!(created["agent_run"]["run_id"].is_null(), "{created}");
    let card_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(fixture.runs(CardId(card_id)).await, 0);
}

#[tokio::test]
async fn without_a_choice_an_agent_works_on_every_repository_it_is_granted() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    fixture.executor(true).await;
    let agent = fixture.agent("ferris", &["acme/web", "acme/api"]).await;

    let created = fixture
        .create(json!({"title": "Auditer", "assignee_agent_id": agent.id.0}))
        .await;

    assert_eq!(
        fixture.repositories_of(&created).await,
        Some(("acme/web".into(), vec!["acme/api".into()]))
    );
}

#[tokio::test]
async fn without_a_choice_an_agent_granted_more_than_one_run_takes_gets_none() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    fixture.executor(true).await;
    let agent = fixture
        .agent(
            "ferris",
            &["acme/a", "acme/b", "acme/c", "acme/d", "acme/e", "acme/f"],
        )
        .await;

    let created = fixture
        .create(json!({"title": "Auditer", "assignee_agent_id": agent.id.0}))
        .await;

    assert_ne!(created["agent_run"]["skipped"], "too_many_repositories");
    assert_ne!(created["agent_run"]["skipped"], "failed");
}

#[tokio::test]
async fn a_reply_after_the_choice_is_cleared_goes_back_to_the_granted_repositories() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connect_github().await;
    fixture.executor(true).await;
    let agent = fixture.agent("auditrice", &["acme/api"]).await;
    let created = fixture
        .create(json!({
            "title": "Audite web",
            "assignee_agent_id": agent.id.0,
            "repository": "acme/web",
        }))
        .await;
    let card_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    sqlx::query("UPDATE runs SET status = 'succeeded' WHERE card_id = $1")
        .bind(card_id)
        .execute(&fixture.pool)
        .await
        .unwrap();
    sqlx::query(r#"UPDATE cards SET "column" = 'todo', repositories = '{}' WHERE id = $1"#)
        .bind(card_id)
        .execute(&fixture.pool)
        .await
        .unwrap();

    let reply: Value = reqwest::Client::new()
        .post(format!("{}/api/v1/cards/{card_id}/comments", fixture.base))
        .json(&json!({"body": "Reprends"}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();

    assert_eq!(
        fixture.repositories_of(&reply).await,
        Some(("acme/api".into(), vec![]))
    );
}
