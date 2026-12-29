#![allow(clippy::unwrap_used)]

use std::time::{SystemTime, UNIX_EPOCH};

use axum::{Router, extract::State, routing::get};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use matos_auth::{AcceptedClients, FerrisKeyVerifier};
use matos_common::OrganizationId;
use matos_core::{
    MatosUseCase,
    domain::{
        agent_identity::AgentClientId, authorization::Subject, client::service::CreateClient,
        crew::service::CreateAgent, project::service::CreateProject,
        run::service::SubmitTranscript,
    },
    infrastructure::postgres,
};
use matos_mcp_kanban::router;
use rmcp::{
    ServiceExt,
    model::{CallToolRequestParams, CallToolResult, ClientConfig},
    transport::{
        StreamableHttpClientTransport, streamable_http_client::StreamableHttpClientTransportConfig,
    },
};
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

const KEY_A_PEM: &str = include_str!("../../../libs/auth/tests/fixtures/test-only-key-a.pem");
const KEY_A_JWK: &str = include_str!("../../../libs/auth/tests/fixtures/test-only-key-a.jwk.json");
const AGENT: &str = "matos-agent-writer";
const CAPTAIN: &str = "matos-agent-captain";
const AUDIENCE: &str = "matos-mcp";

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
struct IdpState {
    issuer: String,
    keys: Value,
}

async fn discovery(State(state): State<IdpState>) -> axum::Json<Value> {
    axum::Json(json!({
        "issuer": state.issuer,
        "jwks_uri": format!("{}/protocol/openid-connect/jwks.json", state.issuer),
    }))
}

async fn jwks(State(state): State<IdpState>) -> axum::Json<Value> {
    axum::Json(state.keys)
}

struct Harness {
    usecase: Option<MatosUseCase>,
    pool: PgPool,
    organization_id: Uuid,
    issuer: String,
    base: String,
    http: reqwest::Client,
}

async fn identity_provider(realm: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = format!("http://{}/realms/{realm}", listener.local_addr().unwrap());
    let mut key: Value = serde_json::from_str(KEY_A_JWK).unwrap();
    key["kid"] = json!("kid-a");
    let state = IdpState {
        issuer: issuer.clone(),
        keys: json!({ "keys": [key] }),
    };
    let app = Router::new()
        .route(
            &format!("/realms/{realm}/.well-known/openid-configuration"),
            get(discovery),
        )
        .route(
            &format!("/realms/{realm}/protocol/openid-connect/jwks.json"),
            get(jwks),
        )
        .with_state(state);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    issuer
}

async fn harness() -> Option<Harness> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool: PgPool = postgres::connect(&url, 4).await.unwrap();
    let id = Uuid::now_v7();
    let realm = format!("org-{}", id.simple());
    let issuer = identity_provider(&realm).await;
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(realm)
    .bind(&issuer)
    .execute(&pool)
    .await
    .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let verifier = FerrisKeyVerifier::with_audience(
        AcceptedClients::new([AGENT, CAPTAIN]).with_agent_clients(),
        AUDIENCE,
    );
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    let app = router(usecase.clone(), verifier, base.clone());
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Some(Harness {
        usecase: Some(usecase),
        pool,
        organization_id: id,
        issuer,
        base,
        http: reqwest::Client::new(),
    })
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

impl Harness {
    fn token(&self, audience: &str, delegated: bool) -> String {
        self.token_of(AGENT, audience, delegated)
    }

    fn token_of(&self, agent: &str, audience: &str, delegated: bool) -> String {
        let mut claims = json!({
            "sub": "7b0f0c1e-0000-4000-8000-000000000001",
            "iss": self.issuer,
            "typ": "Bearer",
            "azp": agent,
            "aud": [audience],
            "exp": now() + 300,
            "iat": now(),
        });
        if delegated {
            claims["act"] = json!({"client_id": agent, "sub": "service-account-agent"});
        }
        let mut header = Header::new(Algorithm::RS256);
        header.kid = Some("kid-a".to_owned());
        let key = EncodingKey::from_rsa_pem(KEY_A_PEM.as_bytes()).unwrap();
        jsonwebtoken::encode(&header, &claims, &key).unwrap()
    }

    async fn transcript(&self, body: &str) -> String {
        let usecase = self.usecase.as_ref().unwrap();
        let submitted = usecase
            .submit_transcript(SubmitTranscript {
                subject: Subject {
                    id: "7b0f0c1e-0000-4000-8000-000000000001".into(),
                    organization_id: OrganizationId(self.organization_id),
                    actor: None,
                    is_admin: false,
                },
                title: "Weekly".into(),
                body: body.into(),
                metadata: Default::default(),
                choice: Default::default(),
            })
            .await
            .unwrap();
        submitted.transcript_id.0.to_string()
    }

    fn member(&self) -> Subject {
        Subject {
            id: "7b0f0c1e-0000-4000-8000-000000000001".into(),
            organization_id: OrganizationId(self.organization_id),
            actor: None,
            is_admin: false,
        }
    }

    async fn post_mcp(&self, token: Option<&str>) -> reqwest::Response {
        let mut request = self
            .http
            .post(format!("{}/mcp", self.base))
            .header("accept", "application/json, text/event-stream")
            .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "ping"}));
        if let Some(token) = token {
            request = request.bearer_auth(token);
        }
        request.send().await.unwrap()
    }

    async fn client(
        &self,
        token: String,
    ) -> rmcp::service::RunningService<rmcp::RoleClient, ClientConfig> {
        let transport = StreamableHttpClientTransport::from_config(
            StreamableHttpClientTransportConfig::with_uri(format!("{}/mcp", self.base))
                .auth_header(token),
        );
        ClientConfig::default().serve(transport).await.unwrap()
    }
}

fn call(name: &'static str, arguments: Value) -> CallToolRequestParams {
    CallToolRequestParams::new(name).with_arguments(arguments.as_object().cloned().unwrap())
}

fn payload(result: &CallToolResult) -> Value {
    let value = serde_json::to_value(result).unwrap();
    let text = value["content"][0]["text"].as_str().unwrap_or_default();
    serde_json::from_str(text).unwrap_or(Value::String(text.to_owned()))
}

#[tokio::test]
async fn health_and_protected_resource_metadata_need_no_token() {
    let Some(h) = harness().await else { return };
    let live = h
        .http
        .get(format!("{}/health/live", h.base))
        .send()
        .await
        .unwrap();
    assert_eq!(live.status(), 204);
    let metadata: Value = h
        .http
        .get(format!("{}/.well-known/oauth-protected-resource", h.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(metadata["resource"], h.base);
    assert_eq!(metadata["bearer_methods_supported"], json!(["header"]));
}

#[tokio::test]
async fn a_request_without_a_token_is_challenged() {
    let Some(h) = harness().await else { return };
    let response = h.post_mcp(None).await;
    assert_eq!(response.status(), 401);
    let challenge = response.headers()["www-authenticate"].to_str().unwrap();
    assert!(challenge.starts_with("Bearer"), "{challenge}");
    assert!(
        challenge.contains(&format!(
            r#"resource_metadata="{}/.well-known/oauth-protected-resource""#,
            h.base
        )),
        "{challenge}"
    );
}

#[tokio::test]
async fn a_token_for_another_audience_is_refused() {
    let Some(h) = harness().await else { return };
    let response = h.post_mcp(Some(&h.token("matos-api", true))).await;
    assert_eq!(response.status(), 401);
    assert!(
        response.headers()["www-authenticate"]
            .to_str()
            .unwrap()
            .contains("resource_metadata")
    );
}

#[tokio::test]
async fn a_token_from_an_unknown_issuer_is_refused() {
    let Some(h) = harness().await else { return };
    let mut other = harness().await.unwrap();
    other.base = h.base.clone();
    let response = other.post_mcp(Some(&other.token(AUDIENCE, true))).await;
    assert_eq!(response.status(), 200);
    let stranger = Harness {
        usecase: None,
        pool: h.pool.clone(),
        organization_id: Uuid::nil(),
        issuer: "http://127.0.0.1:1/realms/nobody".into(),
        base: h.base.clone(),
        http: reqwest::Client::new(),
    };
    let response = stranger
        .post_mcp(Some(&stranger.token(AUDIENCE, true)))
        .await;
    assert_eq!(response.status(), 401);
}

#[tokio::test]
async fn a_token_that_is_not_delegated_is_forbidden() {
    let Some(h) = harness().await else { return };
    let response = h.post_mcp(Some(&h.token(AUDIENCE, false))).await;
    assert_eq!(response.status(), 403);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body, json!({"error": "delegation_required"}));
}

#[tokio::test]
async fn a_crew_agents_own_client_acts_as_that_agent_only_while_it_is_active() {
    let Some(h) = harness().await else { return };
    let usecase = h.usecase.as_ref().unwrap();
    let agent = usecase
        .create_crew_agent(
            Subject {
                is_admin: true,
                ..h.member()
            },
            CreateAgent {
                slug: "bernard".into(),
                name: "Bernard".into(),
                role: String::new(),
                description: String::new(),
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
    let client_id = AgentClientId::of(agent.id);
    let token = h.token_of(client_id.as_str(), AUDIENCE, true);
    assert_eq!(h.post_mcp(Some(&token)).await.status(), 401, "pending");

    sqlx::query(
        "UPDATE agent_identities SET status = 'active', client_uuid = 'fk-bernard', \
         secret_nonce = '\\x00', secret_ciphertext = '\\x00' WHERE agent_id = $1",
    )
    .bind(agent.id.0)
    .execute(&h.pool)
    .await
    .unwrap();
    let client = h.client(token.clone()).await;
    let created = client
        .call_tool(call(
            "create_card",
            json!({"title": "Relancer Acme", "description": "Facture en retard"}),
        ))
        .await
        .unwrap();
    assert_eq!(
        created.is_error,
        Some(true),
        "a crew agent proposes no card"
    );
    assert!(
        payload(&created).to_string().contains("card.create denied"),
        "{created:?}"
    );
    let found = client
        .call_tool(call("search_cards", json!({"query": "acme"})))
        .await
        .unwrap();
    assert_ne!(found.is_error, Some(true), "{found:?}");
    client.cancel().await.unwrap();

    sqlx::query("UPDATE agents SET archived = true WHERE id = $1")
        .bind(agent.id.0)
        .execute(&h.pool)
        .await
        .unwrap();
    assert_eq!(h.post_mcp(Some(&token)).await.status(), 401, "archived");

    let stranger = AgentClientId::of(matos_common::AgentId(Uuid::now_v7()));
    let token = h.token_of(stranger.as_str(), AUDIENCE, true);
    assert_eq!(h.post_mcp(Some(&token)).await.status(), 401, "unknown");
}

#[tokio::test]
async fn a_delegated_token_lists_the_seven_tools() {
    let Some(h) = harness().await else { return };
    let client = h.client(h.token(AUDIENCE, true)).await;
    let mut names: Vec<String> = client
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|tool| tool.name.to_string())
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "comment",
            "create_card",
            "list_clients",
            "list_projects",
            "move_card",
            "search_cards",
            "update_card"
        ]
    );
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn an_agent_proposes_a_card_and_cannot_move_it_out_of_proposed() {
    let Some(h) = harness().await else { return };
    let transcript = h.transcript("Elodie : je relance Acme demain.").await;
    let client = h.client(h.token(AUDIENCE, true)).await;

    let missing = client
        .call_tool(call(
            "create_card",
            json!({"title": "Sans source", "description": "x"}),
        ))
        .await
        .unwrap();
    assert_eq!(missing.is_error, Some(true), "{missing:?}");

    let created = client
        .call_tool(call(
            "create_card",
            json!({
                "title": "Relancer Acme",
                "description": "Avant vendredi",
                "provenance": {
                    "transcript_id": transcript,
                    "start": 9,
                    "end": 31,
                    "quote": "je relance Acme demain"
                }
            }),
        ))
        .await
        .unwrap();
    assert_ne!(created.is_error, Some(true), "{created:?}");
    let card = payload(&created);
    assert_eq!(card["column"], "proposed");
    assert_eq!(card["title"], "Relancer Acme");
    let id = card["id"].as_str().unwrap().to_owned();
    let version = card["version"].as_i64().unwrap();

    let moved = client
        .call_tool(call(
            "move_card",
            json!({"card_id": id, "to": "todo", "expected_version": version}),
        ))
        .await
        .unwrap();
    assert_eq!(moved.is_error, Some(true), "{moved:?}");
    assert!(
        payload(&moved)
            .as_str()
            .unwrap_or_default()
            .contains("forbidden"),
        "{moved:?}"
    );

    let commented = client
        .call_tool(call("comment", json!({"card_id": id, "body": "Urgent"})))
        .await
        .unwrap();
    assert_ne!(commented.is_error, Some(true), "{commented:?}");

    let invalid = client
        .call_tool(call("comment", json!({"card_id": "nope", "body": "x"})))
        .await
        .unwrap();
    assert_eq!(invalid.is_error, Some(true));
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn an_agent_card_carries_its_details_and_an_out_of_window_deadline_is_refused() {
    let Some(h) = harness().await else { return };
    let transcript = h.transcript("Elodie : je relance Acme demain.").await;
    let client = h.client(h.token(AUDIENCE, true)).await;
    let create = |extra: Value| {
        let mut arguments = json!({
            "title": "Relancer Acme",
            "description": "x",
            "provenance": {
                "transcript_id": transcript,
                "start": 9,
                "end": 31,
                "quote": "je relance Acme demain"
            }
        });
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().cloned().unwrap());
        call("create_card", arguments)
    };

    let created = client
        .call_tool(create(json!({
            "acceptance_criteria": ["Le mail est parti"],
            "priority": "urgent",
            "estimate": "s"
        })))
        .await
        .unwrap();
    assert_ne!(created.is_error, Some(true), "{created:?}");
    let card = payload(&created);
    assert_eq!(card["priority"], "urgent");
    assert_eq!(card["estimate"], "s");
    assert_eq!(card["acceptance_criteria"][0]["text"], "Le mail est parti");

    for date in ["2001-01-01", "2999-01-01"] {
        let refused = client
            .call_tool(create(json!({ "due_date": date })))
            .await
            .unwrap();
        assert_eq!(refused.is_error, Some(true), "{date}");
        assert!(
            payload(&refused)
                .as_str()
                .unwrap_or_default()
                .contains("omit it"),
            "{refused:?}"
        );
    }
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn the_captain_proposes_without_a_transcript_searches_and_cannot_move_cards() {
    let Some(h) = harness().await else { return };
    let client = h.client(h.token_of(CAPTAIN, AUDIENCE, true)).await;

    let created = client
        .call_tool(call(
            "create_card",
            json!({"title": "Ajouter un README", "description": "Dépôt test d'Acme"}),
        ))
        .await
        .unwrap();
    assert_ne!(created.is_error, Some(true), "{created:?}");
    let card = payload(&created);
    assert_eq!(card["column"], "proposed");
    let id = card["id"].as_str().unwrap().to_owned();

    let found = client
        .call_tool(call("search_cards", json!({"query": "readme acme"})))
        .await
        .unwrap();
    assert_ne!(found.is_error, Some(true), "{found:?}");
    let ids: Vec<_> = payload(&found)
        .as_array()
        .unwrap()
        .iter()
        .map(|card| card["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, std::slice::from_ref(&id));

    for to in ["todo", "rejected", "in_progress"] {
        let moved = client
            .call_tool(call(
                "move_card",
                json!({"card_id": id, "to": to, "expected_version": 1}),
            ))
            .await
            .unwrap();
        assert_eq!(moved.is_error, Some(true), "{to}: {moved:?}");
    }
    let updated = client
        .call_tool(call(
            "update_card",
            json!({"card_id": id, "expected_version": 1, "title": "Autre"}),
        ))
        .await
        .unwrap();
    assert_eq!(updated.is_error, Some(true), "{updated:?}");

    let commented = client
        .call_tool(call("comment", json!({"card_id": id, "body": "À valider"})))
        .await
        .unwrap();
    assert_ne!(commented.is_error, Some(true), "{commented:?}");
    client.cancel().await.unwrap();
}

#[tokio::test]
async fn the_captain_lists_clients_and_projects_and_files_a_card_under_a_project() {
    let Some(h) = harness().await else { return };
    let usecase = h.usecase.as_ref().unwrap();
    let suffix = Uuid::now_v7().simple().to_string();
    let acme = usecase
        .create_client(
            h.member(),
            CreateClient {
                name: format!("Acme {suffix}"),
                aliases: vec!["Acme SA".into()],
                notes: "secret notes".into(),
            },
        )
        .await
        .unwrap();
    let globex = usecase
        .create_client(
            h.member(),
            CreateClient {
                name: format!("Globex {suffix}"),
                aliases: vec![],
                notes: String::new(),
            },
        )
        .await
        .unwrap();
    let site = usecase
        .create_project(
            h.member(),
            CreateProject {
                client_id: Some(acme.id),
                name: format!("Site {suffix}"),
                aliases: vec![],
                repository: Some("acme/site".into()),
                description: String::new(),
            },
        )
        .await
        .unwrap();
    let client = h.client(h.token_of(CAPTAIN, AUDIENCE, true)).await;

    let clients = client
        .call_tool(call("list_clients", json!({"query": suffix})))
        .await
        .unwrap();
    assert_ne!(clients.is_error, Some(true), "{clients:?}");
    let clients = payload(&clients);
    assert_eq!(clients.as_array().unwrap().len(), 2);
    assert!(clients.to_string().contains("Acme SA"));
    assert!(!clients.to_string().contains("secret notes"));

    let projects = client
        .call_tool(call(
            "list_projects",
            json!({"client_id": acme.id.0.to_string()}),
        ))
        .await
        .unwrap();
    let projects = payload(&projects);
    assert_eq!(projects[0]["name"], format!("Site {suffix}"));
    assert_eq!(projects[0]["client"]["id"], acme.id.0.to_string());
    assert_eq!(projects[0]["repository"], "acme/site");
    let none = client
        .call_tool(call(
            "list_projects",
            json!({"client_id": globex.id.0.to_string()}),
        ))
        .await
        .unwrap();
    assert!(payload(&none).as_array().unwrap().is_empty());

    let created = client
        .call_tool(call(
            "create_card",
            json!({
                "title": "Ajouter un README",
                "description": "Pour Acme",
                "project_id": site.id.0.to_string(),
                "priority": "high",
                "estimate": "s",
                "acceptance_criteria": ["Le README décrit l'installation"],
            }),
        ))
        .await
        .unwrap();
    assert_ne!(created.is_error, Some(true), "{created:?}");
    let card = payload(&created);
    assert_eq!(card["column"], "proposed");
    assert_eq!(card["project"]["id"], site.id.0.to_string());
    assert_eq!(card["client"]["id"], acme.id.0.to_string());
    assert_eq!(card["priority"], "high");
    let id = card["id"].as_str().unwrap().to_owned();

    let by_project = client
        .call_tool(call(
            "search_cards",
            json!({"project_id": site.id.0.to_string()}),
        ))
        .await
        .unwrap();
    let ids: Vec<_> = payload(&by_project)
        .as_array()
        .unwrap()
        .iter()
        .map(|card| card["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, std::slice::from_ref(&id));
    let by_other_client = client
        .call_tool(call(
            "search_cards",
            json!({"client_id": globex.id.0.to_string()}),
        ))
        .await
        .unwrap();
    assert!(payload(&by_other_client).as_array().unwrap().is_empty());

    let mismatch = client
        .call_tool(call(
            "create_card",
            json!({
                "title": "Mal rangée",
                "description": "x",
                "project_id": site.id.0.to_string(),
                "client_id": globex.id.0.to_string(),
            }),
        ))
        .await
        .unwrap();
    assert_eq!(mismatch.is_error, Some(true), "{mismatch:?}");
    let unknown = client
        .call_tool(call(
            "create_card",
            json!({
                "title": "Client fantôme",
                "description": "x",
                "client_id": Uuid::now_v7().to_string(),
            }),
        ))
        .await
        .unwrap();
    assert_eq!(unknown.is_error, Some(true), "{unknown:?}");
    let missing = client
        .call_tool(call("search_cards", json!({"query": "fantôme"})))
        .await
        .unwrap();
    assert!(payload(&missing).as_array().unwrap().is_empty());
    client.cancel().await.unwrap();
}
