#![allow(clippy::unwrap_used)]

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use axum::Extension;
use chrono::{Duration, Utc};
use matos_auth::{
    AcceptedClients, ClientCredentials, FerrisKeyTokenExchange, FerrisKeyVerifier, Identity,
};
use matos_common::{AgentId, CoreError, OrganizationId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{
        agent::{SecretToken, Usage},
        agent_identity::{AgentIdentity, ProvisionedClient, ports::AgentIdentityRepository},
        authorization::Subject,
        budget::prices::PriceBook,
        cost::{CostFilter, Period},
        crew::{
            CrewAgent,
            service::{CreateAgent, UpdateAgent},
        },
        provider::{ModelAssignments, ModelRef, ModelTarget, ProviderKind},
        routing::{RouterAnswer, RoutingRequest, ports::TaskRouter},
        run::step::Pricing,
        user_provider::service::PutUserProvider,
    },
    infrastructure::{
        agent_identity::postgres::PgAgentIdentityRepository, crypto::SecretCipher, postgres,
    },
};
use matos_github::{GithubApps, GithubBases};
use matos_handlers::{AppState, Caller, Delegation};
use matos_handlers_cards::routing::TaskRouting;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

const ROUTER_MODEL: &str = "router-small";
const RUST_REASON: &str = "Optimisation mémoire Rust : la tâche vise les allocations du parser.";
const INPUT_TOKENS: u64 = 1_000;
const OUTPUT_TOKENS: u64 = 50;
const ROUTING_COST_MICROS: i64 = 1_100;

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

#[derive(Clone)]
enum Behavior {
    PickByKeyword,
    Answer(Arc<Mutex<String>>),
    Fail,
}

#[derive(Clone)]
struct SimulatedRouter {
    behavior: Behavior,
    calls: Arc<AtomicUsize>,
    seen: Arc<Mutex<Vec<RoutingRequest>>>,
}

impl SimulatedRouter {
    fn new(behavior: Behavior) -> Self {
        Self {
            behavior,
            calls: Arc::default(),
            seen: Arc::default(),
        }
    }
}

fn answer(agent_id: String, reason: &str, target: &ModelTarget) -> RouterAnswer {
    RouterAnswer {
        agent_id,
        reason: reason.into(),
        usage: Usage {
            model: target.model.model.clone(),
            input_tokens: INPUT_TOKENS,
            output_tokens: OUTPUT_TOKENS,
            ..Default::default()
        },
    }
}

impl TaskRouter for SimulatedRouter {
    async fn route(
        &self,
        target: &ModelTarget,
        request: &RoutingRequest,
    ) -> Result<RouterAnswer, CoreError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.seen.lock().unwrap().push(request.clone());
        match &self.behavior {
            Behavior::PickByKeyword => {
                let task = request.task.to_lowercase();
                let chosen = request
                    .candidates
                    .iter()
                    .find(|candidate| {
                        candidate
                            .skills
                            .iter()
                            .any(|skill| task.contains(skill.as_str()))
                    })
                    .map_or_else(|| "none".to_owned(), |candidate| candidate.id.0.to_string());
                Ok(answer(chosen, RUST_REASON, target))
            }
            Behavior::Answer(agent_id) => Ok(answer(
                agent_id.lock().unwrap().clone(),
                "Au hasard.",
                target,
            )),
            Behavior::Fail => Err(CoreError::Internal("the provider is down".into())),
        }
    }
}

struct Fixture {
    pool: PgPool,
    usecase: MatosUseCase,
    organization: Organization,
    base: String,
    router: SimulatedRouter,
}

async fn identity_provider() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let realm = format!("acme-{}", Uuid::now_v7().simple());
    let issuer = format!("http://{}/realms/{realm}", listener.local_addr().unwrap());
    let discovered = json!({
        "issuer": issuer,
        "token_endpoint": format!("{issuer}/protocol/openid-connect/token"),
    });
    let app = axum::Router::new()
        .route(
            &format!("/realms/{realm}/.well-known/openid-configuration"),
            axum::routing::get(move || async move { axum::Json(discovered) }),
        )
        .route(
            &format!("/realms/{realm}/protocol/openid-connect/token"),
            axum::routing::post(|| async {
                axum::Json(json!({
                    "access_token": "token-for-the-agent",
                    "token_type": "Bearer",
                    "expires_in": 300,
                }))
            }),
        );
    tokio::spawn(async move { axum::serve(listener, app).await });
    issuer
}

async fn organization(pool: &PgPool) -> Organization {
    let id = Uuid::now_v7();
    let slug = format!("test-{}", id.simple());
    let issuer_url = identity_provider().await;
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

async fn fixture(behavior: Behavior) -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let organization = organization(&pool).await;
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
    let github = Arc::new(
        GithubApps::new(
            usecase.clone(),
            GithubBases {
                api_base: "http://127.0.0.1:1".into(),
                web_base: "http://127.0.0.1:1".into(),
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
    let router = SimulatedRouter::new(behavior);
    let prices = PriceBook::new(vec![(
        ProviderKind::OpenAiCompatible,
        ROUTER_MODEL.into(),
        Pricing {
            input_per_million_micros: 1_000_000,
            output_per_million_micros: 2_000_000,
        },
    )]);
    let app = matos_handlers_cards::router(github, TaskRouting::new(router.clone(), prices))
        .layer(Extension(caller))
        .with_state(state);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    let fixture = Fixture {
        pool,
        usecase,
        organization,
        base: format!("http://{address}"),
        router,
    };
    fixture.provider().await;
    Some(fixture)
}

async fn activate_identity(pool: &PgPool, agent: &CrewAgent) {
    let now = Utc::now();
    let identity = AgentIdentity::pending(agent.organization_id, agent.id, now).activated(
        ProvisionedClient {
            client_uuid: "fk-test".into(),
            secret: SecretToken::new("agent-secret"),
        },
        now,
    );
    let secrets = SecretCipher::new(&[2u8; 32]).unwrap();
    postgres::with_tx(pool, async |tx| {
        PgAgentIdentityRepository::new(&tx, Some(&secrets))
            .upsert(&identity)
            .await
    })
    .await
    .unwrap();
}

impl Fixture {
    fn subject(&self) -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id: self.organization.id,
            actor: None,
            is_admin: false,
        }
    }

    fn admin(&self) -> Subject {
        Subject {
            is_admin: true,
            ..self.subject()
        }
    }

    async fn provider(&self) {
        self.usecase
            .put_user_provider(PutUserProvider {
                subject: self.subject(),
                kind: ProviderKind::Anthropic,
                secret: Some(SecretToken::new("sk-ant-api03-abcdefgh1234")),
                base_url: None,
                default_model: "claude-sonnet-5-5".into(),
                is_default: None,
            })
            .await
            .unwrap();
    }

    async fn assign_router(&self) {
        let mut assignments = ModelAssignments::defaults("chat", "embed");
        assignments.router = Some(ModelRef {
            provider: ProviderKind::OpenAiCompatible,
            model: ROUTER_MODEL.into(),
            key: None,
        });
        sqlx::query(
            "INSERT INTO model_assignments (organization_id, assignments, updated_by, updated_at) VALUES ($1, $2, 'u', now())",
        )
        .bind(self.organization.id.0)
        .bind(serde_json::to_value(assignments).unwrap())
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn specialist(&self, slug: &str, name: &str, skills: &[&str]) -> CrewAgent {
        let agent = self
            .usecase
            .create_crew_agent(
                self.admin(),
                CreateAgent {
                    slug: slug.into(),
                    name: name.into(),
                    role: name.into(),
                    description: format!("Spécialiste {name}."),
                    model: String::new(),
                    hue: 0,
                    reports_to: None,
                    instructions: "Tu aides.".into(),
                    connector_grants: vec![],
                    repository_grants: vec![],
                },
            )
            .await
            .unwrap();
        let agent = self
            .usecase
            .update_crew_agent(
                self.admin(),
                agent.id,
                UpdateAgent {
                    skills: Some(skills.iter().map(|skill| (*skill).to_owned()).collect()),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        activate_identity(&self.pool, &agent).await;
        agent
    }

    async fn team(&self) -> (CrewAgent, CrewAgent, CrewAgent) {
        (
            self.specialist(
                "rust",
                "Optimisation mémoire Rust",
                &["allocations", "rust"],
            )
            .await,
            self.specialist("devops", "DevOps", &["kubernetes", "docker"])
                .await,
            self.specialist("docs", "Documentation", &["documentation"])
                .await,
        )
    }

    async fn generalist(&self) -> CrewAgent {
        let generalist = self
            .usecase
            .ensure_generalist(self.organization.id)
            .await
            .unwrap();
        activate_identity(&self.pool, &generalist).await;
        generalist
    }

    async fn send(&self, description: &str) -> Value {
        let response = reqwest::Client::new()
            .post(format!("{}/api/v1/cards", self.base))
            .json(&json!({
                "title": "Nouvelle tâche",
                "description": description,
                "assignee_agent_id": "auto",
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 201);
        response.json().await.unwrap()
    }

    async fn thread(&self, card_id: &str) -> Value {
        reqwest::Client::new()
            .get(format!("{}/api/v1/cards/{card_id}", self.base))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap()
    }

    async fn task_agent(&self, run_id: &str) -> Uuid {
        sqlx::query_scalar("SELECT agent_id FROM agent_tasks WHERE run_id = $1")
            .bind(Uuid::parse_str(run_id).unwrap())
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn spend(&self) -> i64 {
        sqlx::query_scalar("SELECT budget_spend($1, NULL, now())")
            .bind(self.organization.id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn events(&self, kind: &str) -> Vec<Value> {
        sqlx::query_scalar(
            "SELECT envelope->'payload' FROM outbox_events WHERE organization_id = $1 AND kind = $2 ORDER BY id",
        )
        .bind(self.organization.id.0)
        .bind(kind)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }
}

fn run_id(created: &Value) -> String {
    created["agent_run"]["run_id"]
        .as_str()
        .unwrap_or_else(|| panic!("{created}"))
        .to_owned()
}

#[tokio::test]
async fn a_rust_allocation_task_goes_to_the_rust_memory_agent_and_the_thread_says_why() {
    let Some(fixture) = fixture(Behavior::PickByKeyword).await else {
        return;
    };
    fixture.assign_router().await;
    let generalist = fixture.generalist().await;
    let (rust, devops, docs) = fixture.team().await;

    let created = fixture.send("réduis les allocations du parser Rust").await;

    assert_eq!(created["routing"]["agent_id"], rust.id.0.to_string());
    assert_eq!(created["routing"]["reason"], RUST_REASON);
    assert_eq!(created["routing"]["fallback"], Value::Null);
    assert_eq!(created["routing"]["router_model"], ROUTER_MODEL);
    assert_eq!(created["assignee_agent_id"], rust.id.0.to_string());
    assert_eq!(fixture.task_agent(&run_id(&created)).await, rust.id.0);
    let seen = fixture.router.seen.lock().unwrap().clone();
    let offered: Vec<AgentId> = seen[0].candidates.iter().map(|c| c.id).collect();
    assert_eq!(offered.len(), 3);
    for agent in [&rust, &devops, &docs] {
        assert!(offered.contains(&agent.id), "{}", agent.name);
    }
    assert!(!offered.contains(&generalist.id));

    let thread = fixture.thread(created["id"].as_str().unwrap()).await;
    assert_eq!(thread["routing"]["agent_id"], rust.id.0.to_string());
    assert_eq!(thread["routing"]["reason"], RUST_REASON);
    let routed = fixture.events("card.routed").await;
    assert_eq!(routed.len(), 1);
    assert_eq!(routed[0]["agent_id"], rust.id.0.to_string());
    assert_eq!(routed[0]["reason"], RUST_REASON);
    assert_eq!(routed[0]["router_model"], ROUTER_MODEL);
    assert_eq!(routed[0]["cost_micros"], ROUTING_COST_MICROS);
    assert_eq!(routed[0]["author"]["subject"], "user-1");
}

#[tokio::test]
async fn without_a_router_model_the_task_goes_to_the_generalist_and_the_thread_says_so() {
    let Some(fixture) = fixture(Behavior::PickByKeyword).await else {
        return;
    };
    let generalist = fixture.generalist().await;
    fixture.team().await;

    let created = fixture.send("réduis les allocations du parser Rust").await;

    assert_eq!(created["routing"]["agent_id"], generalist.id.0.to_string());
    assert_eq!(created["routing"]["fallback"], "no_router");
    assert_eq!(created["routing"]["reason"], Value::Null);
    assert_eq!(created["routing"]["router_model"], Value::Null);
    assert_eq!(fixture.task_agent(&run_id(&created)).await, generalist.id.0);
    assert_eq!(fixture.router.calls.load(Ordering::SeqCst), 0);
    let thread = fixture.thread(created["id"].as_str().unwrap()).await;
    assert_eq!(thread["routing"]["fallback"], "no_router");
}

#[tokio::test]
async fn a_provider_error_sends_the_task_to_the_generalist() {
    let Some(fixture) = fixture(Behavior::Fail).await else {
        return;
    };
    fixture.assign_router().await;
    let generalist = fixture.generalist().await;
    fixture.team().await;

    let created = fixture.send("réduis les allocations").await;

    assert_eq!(created["routing"]["agent_id"], generalist.id.0.to_string());
    assert_eq!(created["routing"]["fallback"], "provider_error");
    assert_eq!(created["routing"]["cost_micros"], 0);
    assert_eq!(fixture.task_agent(&run_id(&created)).await, generalist.id.0);
    assert_eq!(fixture.router.calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_answer_naming_an_archived_agent_never_reaches_it() {
    let named = Arc::new(Mutex::new(String::new()));
    let Some(fixture) = fixture(Behavior::Answer(Arc::clone(&named))).await else {
        return;
    };
    fixture.assign_router().await;
    let generalist = fixture.generalist().await;
    fixture.team().await;
    let archived = fixture.specialist("old", "Ancien", &["rust"]).await;
    fixture
        .usecase
        .update_crew_agent(
            fixture.admin(),
            archived.id,
            UpdateAgent {
                archived: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    *named.lock().unwrap() = archived.id.0.to_string();

    let created = fixture.send("réduis les allocations").await;

    assert_eq!(created["routing"]["agent_id"], generalist.id.0.to_string());
    assert_eq!(created["routing"]["fallback"], "invalid_answer");
    assert_eq!(created["assignee_agent_id"], generalist.id.0.to_string());
    assert_eq!(fixture.task_agent(&run_id(&created)).await, generalist.id.0);
}

#[tokio::test]
async fn the_router_call_counts_in_the_budget_and_the_cost_reports() {
    let Some(fixture) = fixture(Behavior::PickByKeyword).await else {
        return;
    };
    fixture.assign_router().await;
    fixture.generalist().await;
    fixture.team().await;
    let before = fixture.spend().await;

    let created = fixture.send("réduis les allocations du parser Rust").await;

    assert_eq!(created["routing"]["cost_micros"], ROUTING_COST_MICROS);
    assert_eq!(fixture.spend().await - before, ROUTING_COST_MICROS);
    let held: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM budget_reservations WHERE organization_id = $1 AND card_id IS NOT NULL AND status = 'reserved'",
    )
    .bind(fixture.organization.id.0)
    .fetch_one(&fixture.pool)
    .await
    .unwrap();
    assert_eq!(held, 0, "the hold is released once the call is counted");

    let now = Utc::now();
    let period = Period::new(None, Some(now + Duration::hours(1)), now).unwrap();
    let agents = fixture
        .usecase
        .agent_costs(fixture.admin(), period, CostFilter::default())
        .await
        .unwrap();
    let router = agents
        .rows
        .iter()
        .find(|row| row.agent.name == "Router")
        .unwrap();
    assert_eq!(router.spent.cost_micros, ROUTING_COST_MICROS);
    assert_eq!(router.spent.input_tokens, INPUT_TOKENS as i64);
    assert_eq!(router.spent.output_tokens, OUTPUT_TOKENS as i64);
    let users = fixture
        .usecase
        .user_costs(fixture.admin(), period, CostFilter::default())
        .await
        .unwrap();
    assert!(
        users.rows.iter().any(|row| row.user == "user-1"
            && row.models.iter().any(|model| model.model == ROUTER_MODEL))
    );
    let days = fixture
        .usecase
        .day_costs(fixture.admin(), period, CostFilter::default())
        .await
        .unwrap();
    assert!(days.total.cost_micros >= ROUTING_COST_MICROS);
}

#[tokio::test]
async fn a_spent_budget_skips_the_router_and_the_usual_check_refuses_the_run() {
    let Some(fixture) = fixture(Behavior::PickByKeyword).await else {
        return;
    };
    fixture.assign_router().await;
    let generalist = fixture.generalist().await;
    fixture.team().await;
    sqlx::query("INSERT INTO budgets (id, organization_id, monthly_limit_cents, updated_by, updated_at) VALUES ($1, $2, 1, 'admin', now())")
        .bind(Uuid::now_v7())
        .bind(fixture.organization.id.0)
        .execute(&fixture.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO card_routings (id, organization_id, routed_by, agent_id, fallback, cost_micros, created_at) VALUES ($1, $2, 'user-1', $3, 'no_router', 20000, now())")
        .bind(Uuid::now_v7())
        .bind(fixture.organization.id.0)
        .bind(generalist.id.0)
        .execute(&fixture.pool)
        .await
        .unwrap();

    let created = fixture.send("réduis les allocations du parser Rust").await;

    assert_eq!(fixture.router.calls.load(Ordering::SeqCst), 0);
    assert_eq!(created["routing"]["agent_id"], generalist.id.0.to_string());
    assert_eq!(created["routing"]["fallback"], "budget_spent");
    assert_eq!(created["agent_run"]["run_id"], Value::Null);
    assert_eq!(created["agent_run"]["skipped"], "budget_spent");
}

#[tokio::test]
async fn changer_stops_the_routed_run_and_starts_the_picked_agent_keeping_both_choices() {
    let Some(fixture) = fixture(Behavior::PickByKeyword).await else {
        return;
    };
    fixture.assign_router().await;
    fixture.generalist().await;
    let (rust, devops, _) = fixture.team().await;
    let created = fixture.send("réduis les allocations du parser Rust").await;
    let routed_run = run_id(&created);
    let card_id = created["id"].as_str().unwrap().to_owned();

    let response = reqwest::Client::new()
        .post(format!(
            "{}/api/v1/cards/{card_id}/routing/change",
            fixture.base
        ))
        .json(&json!({"agent_id": devops.id.0}))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    let changed: Value = response.json().await.unwrap();
    assert_eq!(changed["routing"]["agent_id"], rust.id.0.to_string());
    assert_eq!(changed["routing"]["reason"], RUST_REASON);
    assert_eq!(
        changed["routing"]["changed_to_agent_id"],
        devops.id.0.to_string()
    );
    assert_eq!(changed["routing"]["changed_by"], "user-1");
    let status: String = sqlx::query_scalar("SELECT status FROM runs WHERE id = $1")
        .bind(Uuid::parse_str(&routed_run).unwrap())
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(status, "cancelled");
    let new_run = run_id(&changed);
    assert_ne!(new_run, routed_run);
    assert_eq!(fixture.task_agent(&new_run).await, devops.id.0);
    let thread = fixture.thread(&card_id).await;
    assert_eq!(thread["card"]["assignee_agent_id"], devops.id.0.to_string());
    assert_eq!(thread["routing"]["agent_id"], rust.id.0.to_string());
    assert_eq!(
        thread["routing"]["changed_to_agent_id"],
        devops.id.0.to_string()
    );
    let rerouted = fixture.events("card.rerouted").await;
    assert_eq!(rerouted.len(), 1);
    assert_eq!(rerouted[0]["from_agent_id"], rust.id.0.to_string());
    assert_eq!(rerouted[0]["agent_id"], devops.id.0.to_string());
}

#[tokio::test]
async fn changer_is_refused_on_a_card_that_was_not_routed() {
    let Some(fixture) = fixture(Behavior::PickByKeyword).await else {
        return;
    };
    let (rust, devops, _) = fixture.team().await;
    let response = reqwest::Client::new()
        .post(format!("{}/api/v1/cards", fixture.base))
        .json(&json!({"title": "À la main", "assignee_agent_id": rust.id.0}))
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 201);
    let created: Value = response.json().await.unwrap();
    assert_eq!(created["routing"], Value::Null);

    let response = reqwest::Client::new()
        .post(format!(
            "{}/api/v1/cards/{}/routing/change",
            fixture.base,
            created["id"].as_str().unwrap()
        ))
        .json(&json!({"agent_id": devops.id.0}))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 422);
    let refused: Value = response.json().await.unwrap();
    assert_eq!(refused["code"], "card_not_routed");
}
