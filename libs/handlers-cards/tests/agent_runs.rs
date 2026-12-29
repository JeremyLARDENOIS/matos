#![allow(clippy::unwrap_used)]

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::Extension;
use chrono::Utc;
use matos_auth::{
    AcceptedClients, Actor, ClientCredentials, FerrisKeyTokenExchange, FerrisKeyVerifier, Identity,
};
use matos_common::{CardId, CoreError, McpConnectorId, OrganizationId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{
        agent::SecretToken,
        agent_identity::AgentClientId,
        authorization::Subject,
        card::edit::EditCard,
        card::{
            Card, Column,
            service::{CreateCard, MoveCard},
        },
        client::links::Change,
        crew::{
            CrewAgent,
            service::{CreateAgent, UpdateAgent},
        },
        execution::{ExecutorModel, harness::Harness},
        mcp::{
            CodeExchange, Discovery, RefreshExchange, TokenSet, ports::McpOAuth,
            service::CreateConnector,
        },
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
use matos_handlers::{AppState, Caller, Delegation};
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

const REDIRECT: &str = "https://console.example/connectors/oauth/callback";

struct FakeOAuth;

impl McpOAuth for FakeOAuth {
    async fn discover(&self, url: &str) -> Result<Discovery, CoreError> {
        Ok(Discovery {
            resource: url.to_owned(),
            issuer: "https://auth.example/realms/mestier".into(),
            authorization_endpoint: "https://auth.example/realms/mestier/auth".into(),
            token_endpoint: "https://auth.example/realms/mestier/token".into(),
            registration_endpoint: "https://auth.example/realms/mestier/register".into(),
            scopes: vec![],
        })
    }

    async fn register_client(&self, _: &str, _: &str, _: &[String]) -> Result<String, CoreError> {
        Ok("client-1".into())
    }

    async fn exchange_code(&self, _: &CodeExchange<'_>) -> Result<TokenSet, CoreError> {
        Ok(TokenSet {
            access_token: SecretToken::new("access"),
            refresh_token: None,
            expires_at: Some(Utc::now() + chrono::Duration::hours(1)),
            scope: None,
        })
    }

    async fn refresh(&self, _: &RefreshExchange<'_>) -> Result<TokenSet, CoreError> {
        Err(CoreError::Conflict("no refresh".into()))
    }
}

struct Fixture {
    pool: PgPool,
    usecase: MatosUseCase,
    organization: Organization,
    base: String,
    exchanges: Exchanges,
}

type Exchanges = Arc<Mutex<Vec<HashMap<String, String>>>>;

/// A realm that answers every token exchange, and keeps the forms it got.
async fn identity_provider() -> (String, Exchanges) {
    let exchanges = Exchanges::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let realm = format!("acme-{}", Uuid::now_v7().simple());
    let issuer = format!("http://{}/realms/{realm}", listener.local_addr().unwrap());
    let discovered = json!({
        "issuer": issuer,
        "token_endpoint": format!("{issuer}/protocol/openid-connect/token"),
    });
    let recorded = exchanges.clone();
    let app = axum::Router::new()
        .route(
            &format!("/realms/{realm}/.well-known/openid-configuration"),
            axum::routing::get(move || async move { axum::Json(discovered) }),
        )
        .route(
            &format!("/realms/{realm}/protocol/openid-connect/token"),
            axum::routing::post(
                move |axum::Form(form): axum::Form<HashMap<String, String>>| async move {
                    recorded.lock().unwrap().push(form);
                    axum::Json(json!({
                        "access_token": "token-for-the-agent",
                        "token_type": "Bearer",
                        "expires_in": 300,
                    }))
                },
            ),
        );
    tokio::spawn(async move { axum::serve(listener, app).await });
    (issuer, exchanges)
}

async fn organization(pool: &PgPool, issuer_url: String) -> Organization {
    let id = Uuid::now_v7();
    let slug = format!("test-{}", id.simple());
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
    let fixture = fixture_as(None).await?;
    fixture.provider().await;
    Some(fixture)
}

async fn fixture_as(actor: Option<&str>) -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let (issuer, exchanges) = identity_provider().await;
    let organization = organization(&pool, issuer).await;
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
            actor: actor.map(|client_id| Actor {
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
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    Some(Fixture {
        pool,
        usecase,
        organization,
        base: format!("http://{address}"),
        exchanges,
    })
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

    async fn connector(&self, slug: &str, connected: bool) -> McpConnectorId {
        let id = self
            .usecase
            .create_mcp_connector(
                self.subject(),
                CreateConnector {
                    url: format!("https://{slug}.example/mcp"),
                    name: Some(slug.to_owned()),
                    slug: Some(slug.to_owned()),
                },
                REDIRECT,
                &FakeOAuth,
            )
            .await
            .unwrap()
            .id;
        if connected {
            let start = self
                .usecase
                .start_mcp_authorization(self.subject(), id, REDIRECT)
                .await
                .unwrap();
            self.usecase
                .complete_mcp_authorization(self.subject(), &start.state, "code", &FakeOAuth)
                .await
                .unwrap();
        }
        id
    }

    async fn agent(&self, slug: &str, grants: &[&str]) -> CrewAgent {
        let agent = self
            .usecase
            .create_crew_agent(
                Subject {
                    is_admin: true,
                    ..self.subject()
                },
                CreateAgent {
                    slug: slug.into(),
                    name: slug.into(),
                    role: String::new(),
                    description: String::new(),
                    model: String::new(),
                    hue: 0,
                    reports_to: None,
                    instructions: "Tu aides.".into(),
                    connector_grants: grants.iter().map(|grant| (*grant).to_owned()).collect(),
                    repository_grants: vec![],
                },
            )
            .await
            .unwrap();
        activate_identity(&self.pool, &SecretCipher::new(&[2u8; 32]).unwrap(), &agent).await;
        agent
    }

    async fn card(&self, agent: Option<&CrewAgent>) -> Card {
        let card = self
            .usecase
            .create_card_linked(
                self.subject(),
                CreateCard {
                    title: "Relancer les factures".into(),
                    description: "Voir Mestier".into(),
                    provenance: None,
                    run_id: None,
                    attributes: Default::default(),
                },
                None,
                None,
            )
            .await
            .unwrap();
        let Some(agent) = agent else { return card };
        let mut edit = EditCard::new(card.version);
        edit.assignee_agent = Change::Set(agent.id);
        self.usecase
            .edit_card(self.subject(), card.id, edit)
            .await
            .unwrap()
    }

    async fn run(&self, card_id: CardId, body: Value) -> reqwest::Response {
        reqwest::Client::new()
            .post(format!("{}/api/v1/cards/{card_id}/agent-runs", self.base))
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
}

fn body(card: &Card) -> Value {
    json!({"expected_version": card.version, "allow_writes": false})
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
async fn a_member_runs_the_assigned_agent_of_a_card() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    let card = fixture.card(Some(&agent)).await;

    let response = fixture
        .run(
            card.id,
            json!({"expected_version": card.version, "allow_writes": true}),
        )
        .await;

    assert_eq!(response.status(), 202);
    let created: Value = response.json().await.unwrap();
    let run_id: Uuid = created["run_id"].as_str().unwrap().parse().unwrap();
    let (status, pipeline, initiated_by, repository): (
        String,
        Vec<String>,
        String,
        Option<String>,
    ) = sqlx::query_as("SELECT status, pipeline, initiated_by, repository FROM runs WHERE id = $1")
        .bind(run_id)
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(status, "queued");
    assert_eq!(pipeline, ["agent_task"]);
    assert_eq!(initiated_by, "user-1");
    assert_eq!(repository, None);
    let (agent_id, allow_writes): (Uuid, bool) =
        sqlx::query_as("SELECT agent_id, allow_writes FROM agent_tasks WHERE run_id = $1")
            .bind(run_id)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(agent_id, agent.id.0);
    assert!(allow_writes);
}

#[tokio::test]
async fn a_start_from_the_console_stores_the_callers_token_exchanged_for_the_agents_client() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    let card = fixture.card(Some(&agent)).await;

    let response = fixture.run(card.id, body(&card)).await;

    assert_eq!(response.status(), 202);
    let created: Value = response.json().await.unwrap();
    let run_id: Uuid = created["run_id"].as_str().unwrap().parse().unwrap();
    let client = AgentClientId::of(agent.id);
    let exchanges = fixture.exchanges.lock().unwrap().clone();
    assert_eq!(exchanges.len(), 1);
    assert_eq!(
        exchanges[0]["grant_type"],
        "urn:ietf:params:oauth:grant-type:token-exchange"
    );
    assert_eq!(exchanges[0]["subject_token"], "user-token");
    assert_eq!(exchanges[0]["audience"], client.as_str());
    let stored: Vec<String> =
        sqlx::query_scalar("SELECT agent_client_id FROM run_delegations WHERE run_id = $1")
            .bind(run_id)
            .fetch_all(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(stored, [client.as_str()]);
}

#[tokio::test]
async fn an_agent_whose_identity_is_not_active_is_a_409_and_exchanges_nothing() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    sqlx::query(
        "UPDATE agent_identities SET status = 'pending', client_uuid = NULL, \
         secret_nonce = NULL, secret_ciphertext = NULL WHERE agent_id = $1",
    )
    .bind(agent.id.0)
    .execute(&fixture.pool)
    .await
    .unwrap();
    let card = fixture.card(Some(&agent)).await;

    let response = fixture.run(card.id, body(&card)).await;

    assert_eq!(response.status(), 409);
    let refused: Value = response.json().await.unwrap();
    assert_eq!(refused["code"], "agent_identity_not_active");
    assert!(
        refused["message"]
            .as_str()
            .unwrap()
            .contains("FerrisKey identity")
    );
    assert!(fixture.exchanges.lock().unwrap().is_empty());
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn allow_writes_defaults_to_false() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    let card = fixture.card(Some(&agent)).await;

    let response = fixture
        .run(card.id, json!({"expected_version": card.version}))
        .await;

    assert_eq!(response.status(), 202);
    let allowed: bool =
        sqlx::query_scalar("SELECT allow_writes FROM agent_tasks WHERE card_id = $1")
            .bind(card.id.0)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert!(!allowed);
}

#[tokio::test]
async fn a_stale_version_is_a_409_and_queues_nothing() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    let card = fixture.card(Some(&agent)).await;

    let response = fixture
        .run(card.id, json!({"expected_version": card.version - 1}))
        .await;

    let (status, code, _) = failure(response).await;
    assert_eq!((status, code.as_str()), (409, "conflict"));
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn a_card_without_an_agent_is_a_422() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let card = fixture.card(None).await;

    let (status, code, _) = failure(fixture.run(card.id, body(&card)).await).await;

    assert_eq!((status, code.as_str()), (422, "card_without_agent"));
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn an_archived_agent_is_a_422() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    let card = fixture.card(Some(&agent)).await;
    fixture
        .usecase
        .update_crew_agent(
            Subject {
                is_admin: true,
                ..fixture.subject()
            },
            agent.id,
            UpdateAgent {
                archived: Some(true),
                ..UpdateAgent::default()
            },
        )
        .await
        .unwrap();

    let (status, code, _) = failure(fixture.run(card.id, body(&card)).await).await;

    assert_eq!((status, code.as_str()), (422, "agent_archived"));
}

#[tokio::test]
async fn a_missing_connection_is_a_409_naming_the_connector() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    fixture.connector("odoo-demo", false).await;
    let agent = fixture.agent("darnold", &["mestier", "odoo-demo"]).await;
    let card = fixture.card(Some(&agent)).await;

    let (status, code, message) = failure(fixture.run(card.id, body(&card)).await).await;

    assert_eq!((status, code.as_str()), (409, "not_connected"));
    assert!(message.contains("odoo-demo"), "{message}");
    assert!(!message.contains("mestier"), "{message}");
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn a_second_active_run_on_the_card_is_a_409() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    let card = fixture.card(Some(&agent)).await;
    assert_eq!(fixture.run(card.id, body(&card)).await.status(), 202);

    let (status, code, message) = failure(fixture.run(card.id, body(&card)).await).await;

    assert_eq!((status, code.as_str()), (409, "conflict"));
    assert_eq!(message, "execution_already_active");
    assert_eq!(fixture.runs(card.id).await, 1);
}

#[tokio::test]
async fn an_agent_caller_is_refused() {
    let Some(fixture) = fixture_as(Some("matos-agent-writer")).await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    let card = fixture.card(Some(&agent)).await;

    let (status, code, _) = failure(fixture.run(card.id, body(&card)).await).await;

    assert_eq!((status, code.as_str()), (403, "forbidden"));
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn a_card_of_another_organization_is_a_404() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let other = organization(
        &fixture.pool,
        format!("http://idp.test/realms/{}", Uuid::now_v7()),
    )
    .await;
    let foreign = fixture
        .usecase
        .create_card_linked(
            Subject {
                id: "user-9".into(),
                organization_id: other.id,
                actor: None,
                is_admin: false,
            },
            CreateCard {
                title: "Ailleurs".into(),
                description: String::new(),
                provenance: None,
                run_id: None,
                attributes: Default::default(),
            },
            None,
            None,
        )
        .await
        .unwrap();

    let (status, code, _) = failure(fixture.run(foreign.id, body(&foreign)).await).await;

    assert_eq!((status, code.as_str()), (404, "not_found"));
    assert_eq!(fixture.runs(foreign.id).await, 0);
}

#[tokio::test]
async fn an_unknown_card_is_a_404_and_a_malformed_body_is_refused() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let (status, code, _) = failure(
        fixture
            .run(CardId::new(), json!({"expected_version": 1}))
            .await,
    )
    .await;
    assert_eq!((status, code.as_str()), (404, "not_found"));
    let malformed = fixture
        .run(CardId::new(), json!({"allow_writes": true}))
        .await;
    assert!(malformed.status().is_client_error());
}

#[tokio::test]
async fn without_a_provider_of_the_callers_or_the_organizations_the_run_is_a_409_no_provider() {
    let Some(fixture) = fixture_as(None).await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    let card = fixture.card(Some(&agent)).await;

    let refused = fixture.run(card.id, body(&card)).await;
    let (status, code, message) = failure(refused).await;

    assert_eq!(status, 409);
    assert_eq!(code, "no_provider");
    assert_eq!(
        message,
        "no LLM provider is connected: add a key in the provider settings"
    );
    assert_eq!(fixture.runs(card.id).await, 0);

    fixture.provider().await;
    let accepted = fixture.run(card.id, body(&card)).await;
    assert_eq!(accepted.status(), 202);
    assert_eq!(fixture.runs(card.id).await, 1);
}

impl Fixture {
    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let response = reqwest::Client::new()
            .post(format!("{}{path}", self.base))
            .json(&body)
            .send()
            .await
            .unwrap();
        (response.status().as_u16(), response.json().await.unwrap())
    }
}

#[tokio::test]
async fn creating_a_card_for_an_agent_starts_it_writes_off() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;

    let (status, created) = fixture
        .post(
            "/api/v1/cards",
            json!({"title": "Lister les projets", "assignee_agent_id": agent.id.0}),
        )
        .await;

    assert_eq!(status, 201);
    assert_eq!(created["title"], "Lister les projets");
    let run_id: Uuid = created["agent_run"]["run_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(created["agent_run"]["skipped"].is_null());
    let allowed: bool =
        sqlx::query_scalar("SELECT allow_writes FROM agent_tasks WHERE run_id = $1")
            .bind(run_id)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert!(!allowed);
}

#[tokio::test]
async fn a_card_without_an_agent_starts_nothing() {
    let Some(fixture) = fixture().await else {
        return;
    };

    let (status, created) = fixture
        .post("/api/v1/cards", json!({"title": "Sans agent"}))
        .await;

    assert_eq!(status, 201);
    assert!(created["agent_run"].is_null());
}

#[tokio::test]
async fn a_refused_start_keeps_the_card_and_says_why() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", false).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;

    let (status, created) = fixture
        .post(
            "/api/v1/cards",
            json!({"title": "Lister", "assignee_agent_id": agent.id.0}),
        )
        .await;

    assert_eq!(status, 201);
    assert!(created["agent_run"]["run_id"].is_null());
    assert_eq!(created["agent_run"]["skipped"], "not_connected");
    let card_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(fixture.runs(CardId(card_id)).await, 0);
}

#[tokio::test]
async fn a_reply_starts_the_agent_again_and_a_reply_during_a_run_queues_nothing_more() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    let card = fixture.card(Some(&agent)).await;
    let card = fixture
        .usecase
        .move_card(
            fixture.subject(),
            card.id,
            MoveCard {
                to: Column::Todo,
                expected_version: card.version,
                run_id: None,
            },
        )
        .await
        .unwrap();
    let path = format!("/api/v1/cards/{}/comments", card.id);

    let (status, first) = fixture.post(&path, json!({"body": "Vas-y"})).await;
    assert_eq!(status, 201);
    assert_eq!(first["body"], "Vas-y");
    assert!(first["agent_run"]["run_id"].is_string());

    let (status, second) = fixture.post(&path, json!({"body": "Et aussi…"})).await;
    assert_eq!(status, 201);
    assert_eq!(second["agent_run"]["skipped"], "agent_busy");
    assert_eq!(fixture.runs(card.id).await, 1);
}

impl Fixture {
    async fn working_card(&self, slug: &str) -> (Card, Uuid) {
        self.connector(slug, true).await;
        let agent = self.agent(slug, &[slug]).await;
        let card = self.card(Some(&agent)).await;
        let card = self
            .usecase
            .move_card(
                self.subject(),
                card.id,
                MoveCard {
                    to: Column::Todo,
                    expected_version: card.version,
                    run_id: None,
                },
            )
            .await
            .unwrap();
        let path = format!("/api/v1/cards/{}/comments", card.id);
        let (status, first) = self.post(&path, json!({"body": "Vas-y"})).await;
        assert_eq!(status, 201);
        let run_id = first["agent_run"]["run_id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        (card, run_id)
    }

    async fn run_status(&self, run_id: Uuid) -> String {
        sqlx::query_scalar("SELECT status::text FROM runs WHERE id = $1")
            .bind(run_id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn active_runs(&self, card_id: CardId) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM runs WHERE card_id = $1 AND status::text IN ('queued', 'running')",
        )
        .bind(card_id.0)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn comments(&self, card_id: CardId) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM card_comments WHERE card_id = $1")
            .bind(card_id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn stop_and_send_cancels_the_active_run_and_starts_a_new_one() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let (card, old) = fixture.working_card("interrupt-a").await;
    let path = format!("/api/v1/cards/{}/comments", card.id);

    let (status, posted) = fixture
        .post(&path, json!({"body": "Stop", "interrupt": true}))
        .await;

    assert_eq!(status, 201);
    assert_eq!(posted["body"], "Stop");
    let new = posted["agent_run"]["run_id"].as_str().unwrap();
    assert_ne!(new, old.to_string());
    assert_eq!(fixture.run_status(old).await, "cancelled");
    assert_eq!(fixture.active_runs(card.id).await, 1);
    assert_eq!(fixture.comments(card.id).await, 2);
}

#[tokio::test]
async fn sending_a_queued_reply_now_cancels_the_run_and_starts_a_new_one() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let (card, old) = fixture.working_card("interrupt-now").await;
    let comments = format!("/api/v1/cards/{}/comments", card.id);
    let (_, queued) = fixture.post(&comments, json!({"body": "Attends"})).await;
    assert_eq!(queued["agent_run"]["skipped"], "agent_busy");

    let (status, answer) = fixture
        .post(&format!("/api/v1/cards/{}/interrupt", card.id), json!({}))
        .await;

    assert_eq!(status, 200);
    let new = answer["agent_run"]["run_id"].as_str().unwrap();
    assert_ne!(new, old.to_string());
    assert_eq!(fixture.run_status(old).await, "cancelled");
    assert_eq!(fixture.active_runs(card.id).await, 1);
    assert_eq!(fixture.comments(card.id).await, 2);
}

#[tokio::test]
async fn a_reply_without_interrupt_cancels_nothing() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let (card, old) = fixture.working_card("interrupt-b").await;
    let path = format!("/api/v1/cards/{}/comments", card.id);

    let (status, posted) = fixture
        .post(&path, json!({"body": "Attends", "interrupt": false}))
        .await;

    assert_eq!(status, 201);
    assert_eq!(posted["agent_run"]["skipped"], "agent_busy");
    assert_ne!(fixture.run_status(old).await, "cancelled");
    assert_eq!(fixture.active_runs(card.id).await, 1);
}

#[tokio::test]
async fn stop_and_send_without_an_active_run_is_a_normal_comment() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("interrupt-c", true).await;
    let agent = fixture.agent("interrupt-c", &["interrupt-c"]).await;
    let card = fixture.card(Some(&agent)).await;
    let card = fixture
        .usecase
        .move_card(
            fixture.subject(),
            card.id,
            MoveCard {
                to: Column::Todo,
                expected_version: card.version,
                run_id: None,
            },
        )
        .await
        .unwrap();

    let (status, posted) = fixture
        .post(
            &format!("/api/v1/cards/{}/comments", card.id),
            json!({"body": "Vas-y", "interrupt": true}),
        )
        .await;

    assert_eq!(status, 201);
    assert!(posted["agent_run"]["run_id"].is_string());
    assert_eq!(fixture.runs(card.id).await, 1);
}

#[tokio::test]
async fn stop_and_send_by_someone_else_keeps_the_run_and_says_so() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let (card, old) = fixture.working_card("interrupt-d").await;
    sqlx::query("UPDATE runs SET initiated_by = 'someone-else' WHERE id = $1")
        .bind(old)
        .execute(&fixture.pool)
        .await
        .unwrap();
    let path = format!("/api/v1/cards/{}/comments", card.id);

    let (status, posted) = fixture
        .post(&path, json!({"body": "Stop", "interrupt": true}))
        .await;

    assert_eq!(status, 201);
    assert_eq!(posted["body"], "Stop");
    assert_eq!(posted["agent_run"]["skipped"], "cancel_forbidden");
    assert_ne!(fixture.run_status(old).await, "cancelled");
    assert_eq!(fixture.runs(card.id).await, 1);
    assert_eq!(fixture.comments(card.id).await, 2);
}

#[tokio::test]
async fn a_reply_on_a_card_without_an_agent_only_comments() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let card = fixture.card(None).await;

    let (status, posted) = fixture
        .post(
            &format!("/api/v1/cards/{}/comments", card.id),
            json!({"body": "Note"}),
        )
        .await;

    assert_eq!(status, 201);
    assert!(posted["agent_run"].is_null());
    assert_eq!(fixture.runs(card.id).await, 0);
}

#[tokio::test]
async fn assigning_an_agent_starts_it() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    let (_, created) = fixture
        .post("/api/v1/cards", json!({"title": "À assigner"}))
        .await;
    let card_id = created["id"].as_str().unwrap();

    let response = reqwest::Client::new()
        .patch(format!("{}/api/v1/cards/{card_id}", fixture.base))
        .json(&json!({"expected_version": created["version"], "assignee_agent_id": agent.id.0}))
        .send()
        .await
        .unwrap();

    assert_eq!(response.status(), 200);
    let patched: Value = response.json().await.unwrap();
    assert!(patched["agent_run"]["run_id"].is_string());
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

async fn limit_autonomy(fixture: &Fixture, agent: &CrewAgent, autonomy: &str) {
    fixture
        .usecase
        .update_crew_agent(
            Subject {
                is_admin: true,
                ..fixture.subject()
            },
            agent.id,
            matos_core::domain::crew::service::UpdateAgent {
                config: Some(json!({"autonomy": autonomy})),
                ..Default::default()
            },
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn spec_env_7_an_agent_capped_to_ask_never_receives_allow_writes() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    limit_autonomy(&fixture, &agent, "ask").await;
    let card = fixture.card(Some(&agent)).await;

    let refused = fixture
        .run(
            card.id,
            json!({"expected_version": card.version, "allow_writes": true}),
        )
        .await;
    assert_eq!(refused.status(), 403);
    assert_eq!(fixture.runs(card.id).await, 0);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 \
         AND action = 'agent.run' AND NOT allowed",
    )
    .bind(fixture.organization.id.0)
    .fetch_one(&fixture.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    let started = fixture.run(card.id, body(&card)).await;
    assert_eq!(started.status(), 202);
    assert_eq!(fixture.runs(card.id).await, 1);
}

#[tokio::test]
async fn an_agent_capped_to_read_only_starts_read_only_runs_and_refuses_writes() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    limit_autonomy(&fixture, &agent, "read_only").await;
    let card = fixture.card(Some(&agent)).await;

    let refused = fixture
        .run(
            card.id,
            json!({"expected_version": card.version, "allow_writes": true}),
        )
        .await;
    let started = fixture.run(card.id, body(&card)).await;

    assert_eq!(refused.status(), 403);
    assert_eq!(started.status(), 202);
}

#[tokio::test]
async fn an_agent_left_at_auto_still_receives_allow_writes() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.connector("mestier", true).await;
    let agent = fixture.agent("darnold", &["mestier"]).await;
    limit_autonomy(&fixture, &agent, "auto").await;
    let card = fixture.card(Some(&agent)).await;

    let started = fixture
        .run(
            card.id,
            json!({"expected_version": card.version, "allow_writes": true}),
        )
        .await;

    assert_eq!(started.status(), 202);
}

impl Fixture {
    async fn openai(&self) {
        self.usecase
            .put_user_provider(PutUserProvider {
                subject: self.subject(),
                kind: ProviderKind::OpenAi,
                secret: Some(SecretToken::new("sk-openai-test-1234")),
                base_url: None,
                default_model: "gpt-6.1-sol".into(),
                is_default: None,
            })
            .await
            .unwrap();
    }

    async fn generalist(&self) -> CrewAgent {
        let generalist = self
            .usecase
            .ensure_generalist(self.organization.id)
            .await
            .unwrap();
        activate_identity(
            &self.pool,
            &SecretCipher::new(&[2u8; 32]).unwrap(),
            &generalist,
        )
        .await;
        generalist
    }

    async fn create_card(&self, body: Value) -> reqwest::Response {
        reqwest::Client::new()
            .post(format!("{}/api/v1/cards", self.base))
            .json(&body)
            .send()
            .await
            .unwrap()
    }

    async fn cards(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM cards WHERE organization_id = $1")
            .bind(self.organization.id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn task_model(&self, run_id: Uuid) -> (Uuid, Option<String>, Option<String>) {
        sqlx::query_as("SELECT agent_id, provider, model FROM agent_tasks WHERE run_id = $1")
            .bind(run_id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_task_without_a_specialized_agent_runs_on_the_generalist_with_the_codex_harness() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.openai().await;
    let generalist = fixture.generalist().await;

    let response = fixture
        .create_card(json!({"title": "Résumer le ticket", "model": "gpt-6.1-sol"}))
        .await;

    assert_eq!(response.status(), 201);
    let created: Value = response.json().await.unwrap();
    assert_eq!(created["agent_run"]["model"], "gpt-6.1-sol");
    let run_id: Uuid = created["agent_run"]["run_id"]
        .as_str()
        .unwrap_or_else(|| panic!("{created}"))
        .parse()
        .unwrap();
    let (agent_id, provider, model) = fixture.task_model(run_id).await;
    assert_eq!(agent_id, generalist.id.0);
    assert_eq!(provider.as_deref(), Some("openai"));
    let model = model.unwrap();
    assert_eq!(model, "gpt-6.1-sol");
    assert_eq!(
        ExecutorModel::try_from(model).unwrap().harness(),
        Harness::Codex
    );
}

#[tokio::test]
async fn a_run_model_replaces_the_model_of_any_agent_for_that_run_only() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.openai().await;
    let agent = fixture.agent("darnold", &[]).await;
    let card = fixture.card(Some(&agent)).await;

    let response = fixture
        .run(
            card.id,
            json!({"expected_version": card.version, "model": "gpt-6-luna"}),
        )
        .await;

    assert_eq!(response.status(), 202);
    let started: Value = response.json().await.unwrap();
    assert_eq!(started["model"], "gpt-6-luna");
    let run_id: Uuid = started["run_id"].as_str().unwrap().parse().unwrap();
    let (agent_id, provider, model) = fixture.task_model(run_id).await;
    assert_eq!(agent_id, agent.id.0);
    assert_eq!(provider.as_deref(), Some("openai"));
    assert_eq!(model.as_deref(), Some("gpt-6-luna"));
    let unchanged = fixture
        .usecase
        .get_crew_agent(fixture.subject(), agent.id)
        .await
        .unwrap();
    assert_eq!(unchanged.model, "");
}

#[tokio::test]
async fn a_model_no_connected_provider_serves_is_a_422_and_starts_nothing() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.generalist().await;
    let agent = fixture.agent("darnold", &[]).await;
    let card = fixture.card(Some(&agent)).await;
    let before = fixture.cards().await;

    for model in ["gpt-6.1-sol", "gpt-4o"] {
        let (status, code, _) = failure(
            fixture
                .create_card(json!({"title": "Résumer le ticket", "model": model}))
                .await,
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (422, "model_not_available"),
            "{model}"
        );

        let (status, code, _) = failure(
            fixture
                .run(
                    card.id,
                    json!({"expected_version": card.version, "model": model}),
                )
                .await,
        )
        .await;
        assert_eq!(
            (status, code.as_str()),
            (422, "model_not_available"),
            "{model}"
        );
    }

    assert_eq!(fixture.cards().await, before);
    assert_eq!(fixture.runs(card.id).await, 0);
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM runs WHERE organization_id = $1")
        .bind(fixture.organization.id.0)
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(runs, 0);
}

impl Fixture {
    async fn patch(&self, card_id: &str, body: Value) -> (u16, Value) {
        let response = reqwest::Client::new()
            .patch(format!("{}/api/v1/cards/{card_id}", self.base))
            .json(&body)
            .send()
            .await
            .unwrap();
        (response.status().as_u16(), response.json().await.unwrap())
    }

    async fn version(&self, card_id: &str) -> i32 {
        sqlx::query_scalar("SELECT version FROM cards WHERE id = $1::uuid")
            .bind(card_id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn reply(&self, card_id: &str) -> Option<String> {
        let (status, posted) = self
            .post(
                &format!("/api/v1/cards/{card_id}/comments"),
                json!({"body": "Continue", "interrupt": true}),
            )
            .await;
        assert_eq!(status, 201, "{posted}");
        let run_id = posted["agent_run"]["run_id"]
            .as_str()
            .unwrap_or_else(|| panic!("{posted}"))
            .parse()
            .unwrap();
        self.task_model(run_id).await.2
    }
}

#[tokio::test]
async fn the_model_of_a_task_serves_every_reply_until_a_member_goes_back_to_the_agents() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.openai().await;
    let generalist = fixture.generalist().await;
    let created: Value = fixture
        .create_card(json!({"title": "Résumer le ticket", "model": "gpt-6.1-sol"}))
        .await
        .json()
        .await
        .unwrap();
    let card = created["id"].as_str().unwrap();
    assert_eq!(created["model"], "gpt-6.1-sol");

    assert_eq!(fixture.reply(card).await.as_deref(), Some("gpt-6.1-sol"));

    let version = fixture.version(card).await;
    let (status, patched) = fixture
        .patch(
            card,
            json!({"expected_version": version, "model": "gpt-6-luna"}),
        )
        .await;
    assert_eq!(status, 200, "{patched}");
    assert_eq!(patched["model"], "gpt-6-luna");
    assert_eq!(patched["assignee_agent_id"], generalist.id.0.to_string());
    assert_eq!(fixture.reply(card).await.as_deref(), Some("gpt-6-luna"));

    let version = fixture.version(card).await;
    let (status, patched) = fixture
        .patch(card, json!({"expected_version": version, "model": null}))
        .await;
    assert_eq!(status, 200, "{patched}");
    assert_eq!(patched["model"], Value::Null);
    assert_ne!(fixture.reply(card).await.as_deref(), Some("gpt-6-luna"));
}

#[tokio::test]
async fn another_agent_does_not_inherit_the_model_of_the_task_unless_it_is_given_with_it() {
    let Some(fixture) = fixture().await else {
        return;
    };
    fixture.openai().await;
    fixture.generalist().await;
    let first = fixture.agent("darnold", &[]).await;
    let second = fixture.agent("garrick", &[]).await;
    let created: Value = fixture
        .create_card(json!({"title": "Résumer le ticket", "model": "gpt-6.1-sol"}))
        .await
        .json()
        .await
        .unwrap();
    let card = created["id"].as_str().unwrap();

    let version = fixture.version(card).await;
    let (status, patched) = fixture
        .patch(
            card,
            json!({"expected_version": version, "assignee_agent_id": first.id, "model": "gpt-6-luna"}),
        )
        .await;
    assert_eq!(status, 200, "{patched}");
    assert_eq!(patched["model"], "gpt-6-luna");

    let version = fixture.version(card).await;
    let (status, patched) = fixture
        .patch(
            card,
            json!({"expected_version": version, "assignee_agent_id": second.id}),
        )
        .await;
    assert_eq!(status, 200, "{patched}");
    assert_eq!(patched["model"], Value::Null);
}

#[tokio::test]
async fn a_task_model_no_connected_provider_serves_is_a_422_and_changes_nothing() {
    let Some(fixture) = fixture().await else {
        return;
    };
    let agent = fixture.agent("darnold", &[]).await;
    let card = fixture.card(Some(&agent)).await;
    let id = card.id.to_string();

    let (status, refused) = fixture
        .patch(
            &id,
            json!({"expected_version": card.version, "model": "gpt-6.1-sol"}),
        )
        .await;

    assert_eq!(status, 422);
    assert_eq!(refused["code"], "model_not_available", "{refused}");
    assert_eq!(fixture.version(&id).await, card.version);
}
