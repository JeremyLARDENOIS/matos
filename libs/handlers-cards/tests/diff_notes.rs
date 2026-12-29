#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::Extension;
use chrono::Utc;
use matos_auth::{
    AcceptedClients, Actor, ClientCredentials, FerrisKeyTokenExchange, FerrisKeyVerifier, Identity,
};
use matos_common::{CardId, CoreError, OrganizationId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{
        agent::SecretToken,
        agent_identity::{AgentIdentity, ProvisionedClient, ports::AgentIdentityRepository},
        authorization::Subject,
        card::{
            Card, Column,
            edit::EditCard,
            service::{CreateCard, MoveCard},
        },
        client::links::Change,
        crew::{CrewAgent, service::CreateAgent},
        mcp::{
            CodeExchange, Discovery, RefreshExchange, TokenSet, ports::McpOAuth,
            service::CreateConnector,
        },
        provider::ProviderKind,
        user_provider::service::PutUserProvider,
    },
    infrastructure::{
        agent_identity::postgres::PgAgentIdentityRepository, crypto::SecretCipher, postgres,
    },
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

async fn fixture_as(actor: Option<&str>) -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let organization = organization(&pool, identity_provider().await).await;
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

    async fn agent(&self, slug: &str) -> CrewAgent {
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
        let connector = self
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
        let start = self
            .usecase
            .start_mcp_authorization(self.subject(), connector, REDIRECT)
            .await
            .unwrap();
        self.usecase
            .complete_mcp_authorization(self.subject(), &start.state, "code", &FakeOAuth)
            .await
            .unwrap();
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
                    connector_grants: vec![slug.to_owned()],
                    repository_grants: vec![],
                },
            )
            .await
            .unwrap();
        let now = Utc::now();
        let identity = AgentIdentity::pending(agent.organization_id, agent.id, now).activated(
            ProvisionedClient {
                client_uuid: "fk-test".into(),
                secret: SecretToken::new("agent-secret"),
            },
            now,
        );
        let secrets = SecretCipher::new(&[2u8; 32]).unwrap();
        postgres::with_tx(&self.pool, async |tx| {
            PgAgentIdentityRepository::new(&tx, Some(&secrets))
                .upsert(&identity)
                .await
        })
        .await
        .unwrap();
        agent
    }

    async fn card(&self, agent: Option<&CrewAgent>) -> Card {
        let card = self
            .usecase
            .create_card(
                self.subject(),
                CreateCard {
                    title: "Refactorer le parseur".into(),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        let Some(agent) = agent else { return card };
        let mut edit = EditCard::new(card.version);
        edit.assignee_agent = Change::Set(agent.id);
        let card = self
            .usecase
            .edit_card(self.subject(), card.id, edit)
            .await
            .unwrap();
        self.usecase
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
            .unwrap()
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> (u16, Value) {
        let request = reqwest::Client::new().request(method, format!("{}{path}", self.base));
        let request = match body {
            Some(body) => request.json(&body),
            None => request,
        };
        let response = request.send().await.unwrap();
        let status = response.status().as_u16();
        let text = response.text().await.unwrap();
        let value = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap()
        };
        (status, value)
    }

    async fn draft(&self, card_id: CardId, path: &str, start: i32, end: i32) -> Value {
        let (status, created) = self
            .call(
                reqwest::Method::POST,
                &format!("/api/v1/cards/{card_id}/diff-notes"),
                Some(json!({
                    "path": path,
                    "start_line": start,
                    "end_line": end,
                    "side": "new",
                    "step_id": 1,
                    "body": format!("Revois {path}"),
                })),
            )
            .await;
        assert_eq!(status, 201, "{created}");
        created
    }

    async fn count(&self, sql: &str, card_id: CardId) -> i64 {
        sqlx::query_scalar(sql)
            .bind(card_id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn a_member_drafts_edits_and_deletes_a_note() {
    let Some(fixture) = fixture_as(None).await else {
        return;
    };
    let card = fixture.card(None).await;
    let created = fixture.draft(card.id, "src/parse.rs", 10, 12).await;
    assert_eq!(created["status"], "draft");
    assert_eq!(created["side"], "new");
    assert_eq!(created["author_subject"], "user-1");
    assert!(created["sent_at"].is_null());
    let note = format!(
        "/api/v1/cards/{}/diff-notes/{}",
        card.id,
        created["id"].as_str().unwrap()
    );

    let (status, edited) = fixture
        .call(
            reqwest::Method::PATCH,
            &note,
            Some(json!({"body": "Extrais une fonction", "end_line": 14})),
        )
        .await;
    assert_eq!(status, 200, "{edited}");
    assert_eq!(edited["body"], "Extrais une fonction");
    assert_eq!(edited["end_line"], 14);

    let list = format!("/api/v1/cards/{}/diff-notes", card.id);
    let (status, listed) = fixture.call(reqwest::Method::GET, &list, None).await;
    assert_eq!(status, 200);
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);

    let (status, _) = fixture.call(reqwest::Method::DELETE, &note, None).await;
    assert_eq!(status, 204);
    let (_, listed) = fixture.call(reqwest::Method::GET, &list, None).await;
    assert!(listed["items"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn bad_lines_are_a_422() {
    let Some(fixture) = fixture_as(None).await else {
        return;
    };
    let card = fixture.card(None).await;
    let (status, body) = fixture
        .call(
            reqwest::Method::POST,
            &format!("/api/v1/cards/{}/diff-notes", card.id),
            Some(
                json!({"path": "a.rs", "start_line": 5, "end_line": 2, "side": "new", "body": "x"}),
            ),
        )
        .await;
    assert_eq!(status, 422, "{body}");
}

#[tokio::test]
async fn sending_the_drafts_replies_once_and_starts_the_agent_again() {
    let Some(fixture) = fixture_as(None).await else {
        return;
    };
    let agent = fixture.agent("notes-a").await;
    let card = fixture.card(Some(&agent)).await;
    let first = fixture.draft(card.id, "src/parse.rs", 10, 12).await;
    fixture.draft(card.id, "README.md", 3, 3).await;

    let (status, sent) = fixture
        .call(
            reqwest::Method::POST,
            &format!("/api/v1/cards/{}/diff-notes/send", card.id),
            Some(json!({})),
        )
        .await;

    assert_eq!(status, 200, "{sent}");
    let body = sent["comment"]["body"].as_str().unwrap();
    assert!(body.contains("`src/parse.rs` lignes 10-12 (côté nouveau)\n> Revois src/parse.rs"));
    assert!(body.contains("`README.md` ligne 3 (côté nouveau)"));
    assert!(sent["agent_run"]["run_id"].is_string(), "{sent}");
    assert_eq!(sent["notes"].as_array().unwrap().len(), 2);
    assert!(
        sent["notes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|note| note["status"] == "sent")
    );
    assert_eq!(
        fixture
            .count(
                "SELECT count(*) FROM card_comments WHERE card_id = $1",
                card.id
            )
            .await,
        1
    );
    assert_eq!(
        fixture
            .count("SELECT count(*) FROM runs WHERE card_id = $1", card.id)
            .await,
        1
    );

    let (status, again) = fixture
        .call(
            reqwest::Method::POST,
            &format!("/api/v1/cards/{}/diff-notes/send", card.id),
            Some(json!({})),
        )
        .await;
    assert_eq!(status, 422, "{again}");

    let note = format!(
        "/api/v1/cards/{}/diff-notes/{}",
        card.id,
        first["id"].as_str().unwrap()
    );
    let (status, resolved) = fixture
        .call(
            reqwest::Method::PATCH,
            &note,
            Some(json!({"status": "resolved"})),
        )
        .await;
    assert_eq!(status, 200, "{resolved}");
    assert_eq!(resolved["status"], "resolved");
    let (_, open) = fixture
        .call(
            reqwest::Method::GET,
            &format!("/api/v1/cards/{}/diff-notes?status=sent", card.id),
            None,
        )
        .await;
    assert_eq!(open["items"].as_array().unwrap().len(), 1);
    assert_eq!(open["items"][0]["path"], "README.md");
}

#[tokio::test]
async fn an_agent_caller_writes_no_note() {
    let Some(fixture) = fixture_as(Some("matos-agent-writer")).await else {
        return;
    };
    let card = fixture.card(None).await;

    let (status, body) = fixture
        .call(
            reqwest::Method::POST,
            &format!("/api/v1/cards/{}/diff-notes", card.id),
            Some(
                json!({"path": "a.rs", "start_line": 1, "end_line": 1, "side": "new", "body": "x"}),
            ),
        )
        .await;

    assert_eq!(status, 403, "{body}");
    assert_eq!(
        fixture
            .count(
                "SELECT count(*) FROM diff_notes WHERE card_id = $1",
                card.id
            )
            .await,
        0
    );
}
