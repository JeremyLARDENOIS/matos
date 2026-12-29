#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use axum::{Extension, Router};
use chrono::{Duration, Utc};
use matos_auth::{AcceptedClients, Actor, FerrisKeyVerifier, Identity};
use matos_common::{AgentId, ApprovalId, CardId, CoreError, OrganizationId, RunId};
use matos_core::{
    MatosUseCase, Organization, OrganizationSlug,
    domain::{
        agent::SecretToken,
        approval::{Approval, ApprovalKind, ApprovalStatus, Verdict},
        authorization::Subject,
        card::service::CreateCard,
        crew::service::CreateAgent,
        execution::{RepositoryRef, issues::IssueDraft, ports::MockCodeHost},
    },
    infrastructure::postgres,
};
use matos_github::{GithubApps, GithubBases};
use matos_handlers::{AppState, Caller, auth::ADMIN_ROLE};
use reqwest::{Method, StatusCode};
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

async fn fixture(actor: Option<&str>) -> Option<Fixture> {
    fixture_as(actor, "user-1", &[], None).await
}

async fn admin_fixture() -> Option<Fixture> {
    fixture_as(None, "user-1", &[ADMIN_ROLE], None).await
}

async fn fixture_as(
    actor: Option<&str>,
    subject: &str,
    roles: &[&str],
    shared: Option<&Fixture>,
) -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let organization = match shared {
        Some(other) => other.organization.clone(),
        None => organization(&pool).await,
    };
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    let state = AppState {
        usecase: usecase.clone(),
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: None,
    };
    let caller = Caller {
        identity: Identity {
            subject: subject.into(),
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
            roles: roles.iter().map(|role| (*role).to_owned()).collect(),
            scopes: vec![],
            expires_at: None,
        },
        organization: organization.clone(),
        token: SecretToken::new("user-token"),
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
    let app: Router = matos_handlers_approvals::router(github)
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
    async fn call(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut request = reqwest::Client::new().request(method, format!("{}{path}", self.base));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap();
        let status = response.status();
        let body = response.json().await.unwrap_or(Value::Null);
        (status, body)
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        self.call(Method::POST, path, Some(body)).await
    }

    async fn get(&self, path: &str) -> (StatusCode, Value) {
        self.call(Method::GET, path, None).await
    }
}

impl Fixture {
    async fn request(&self, title: &str) -> ApprovalId {
        let approval = self
            .usecase
            .request_approval(Approval {
                id: ApprovalId::new(),
                organization_id: self.organization.id,
                kind: ApprovalKind::AgentAction,
                title: title.into(),
                detail: json!({"reason": title}),
                requested_by_agent_id: None,
                card_id: None,
                run_id: None,
                status: ApprovalStatus::Pending,
                decided_by: None,
                decided_at: None,
                decision_note: None,
                created_at: Utc::now(),
                expires_at: Utc::now() + Duration::days(7),
                arguments_hash: None,
                resumed_run_id: None,
            })
            .await
            .unwrap();
        approval.id
    }

    /// A write an agent asked for on a card nobody is assigned to.
    async fn request_tool_call(&self) -> (ApprovalId, CardId) {
        let card = self
            .usecase
            .create_card(
                Subject {
                    id: "user-1".into(),
                    organization_id: self.organization.id,
                    actor: None,
                    is_admin: false,
                },
                CreateCard {
                    title: "Relancer le client".into(),
                    description: String::new(),
                    provenance: None,
                    run_id: None,
                    attributes: Default::default(),
                },
            )
            .await
            .unwrap();
        let mut approval = Approval::tool_call(
            self.organization.id,
            (AgentId::new(), "Darnold"),
            card.id,
            RunId::new(),
            "mestier__create_order",
            &json!({"q": "x"}),
            Utc::now(),
        );
        approval.requested_by_agent_id = None;
        approval.run_id = None;
        let approval = self.usecase.request_approval(approval).await.unwrap();
        (approval.id, card.id)
    }

    async fn request_issue_proposal(&self, initiator: &str) -> (ApprovalId, CardId) {
        let card = self
            .usecase
            .create_card(
                Subject {
                    id: "user-1".into(),
                    organization_id: self.organization.id,
                    actor: None,
                    is_admin: false,
                },
                CreateCard {
                    title: "Auditer".into(),
                    description: String::new(),
                    provenance: None,
                    run_id: None,
                    attributes: Default::default(),
                },
            )
            .await
            .unwrap();
        let run = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, created_at) \
             VALUES ($1, $2, $3, $4, 'succeeded', '{execute}', now())",
        )
        .bind(run)
        .bind(self.organization.id.0)
        .bind(card.id.0)
        .bind(initiator)
        .execute(&self.pool)
        .await
        .unwrap();
        let drafts: Vec<IssueDraft> = ["web", "api"]
            .iter()
            .map(|name| IssueDraft {
                repository: format!("acme/{name}").parse::<RepositoryRef>().unwrap(),
                title: format!("Fuite {name}"),
                body: "détails".into(),
            })
            .collect();
        let mut approval = Approval::issue_proposal(
            self.organization.id,
            Some((AgentId::new(), "Auditrice")),
            card.id,
            RunId(run),
            4242,
            &drafts,
            Utc::now(),
        )
        .unwrap();
        approval.requested_by_agent_id = None;
        let approval = self.usecase.request_approval(approval).await.unwrap();
        (approval.id, card.id)
    }

    async fn card_comments(&self, card: CardId) -> Vec<(Option<String>, String)> {
        sqlx::query_as(
            "SELECT author_actor, body FROM card_comments WHERE card_id = $1 ORDER BY created_at",
        )
        .bind(card.0)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn announced(&self, id: ApprovalId, kind: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM outbox_events WHERE partition_key = $1 AND kind = $2",
        )
        .bind(id.0)
        .bind(kind)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }
}

fn titles(list: &Value) -> Vec<&str> {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["title"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn a_pending_approval_is_listed_decided_once_and_announced() {
    let Some(fixture) = admin_fixture().await else {
        return;
    };
    let first = fixture.request("Dépassement de budget").await;
    let second = fixture.request("Accès en écriture au Drive").await;
    assert_eq!(fixture.announced(first, "approval.requested").await, 1);

    let (status, pending) = fixture.get("/api/v1/approvals?status=pending").await;
    assert_eq!(status, StatusCode::OK, "{pending}");
    assert_eq!(
        titles(&pending),
        ["Accès en écriture au Drive", "Dépassement de budget"]
    );
    assert_eq!(pending["pending"], 2);
    let item = &pending["items"][1];
    assert_eq!(item["kind"], "agent_action");
    assert_eq!(item["status"], "pending");
    assert_eq!(item["detail"], json!({"reason": "Dépassement de budget"}));
    assert_eq!(item["decided_by"], Value::Null);

    let path = format!("/api/v1/approvals/{first}");
    let (status, decided) = fixture
        .post(
            &format!("{path}/decide"),
            json!({"decision": "reject", "note": " trop cher "}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{decided}");
    assert_eq!(decided["status"], "rejected");
    assert_eq!(decided["decided_by"], "user-1");
    assert_eq!(decided["decision_note"], "trop cher");
    assert!(decided["decided_at"].is_string());
    assert_eq!(fixture.announced(first, "approval.decided").await, 1);

    let (status, _) = fixture
        .post(&format!("{path}/decide"), json!({"decision": "approve"}))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(fixture.announced(first, "approval.decided").await, 1);
    let (_, detail) = fixture.get(&path).await;
    assert_eq!(detail["status"], "rejected");

    let (_, rejected) = fixture.get("/api/v1/approvals?status=rejected").await;
    assert_eq!(titles(&rejected), ["Dépassement de budget"]);
    assert_eq!(rejected["pending"], 1);
    let (_, all) = fixture.get("/api/v1/approvals").await;
    assert_eq!(all["items"].as_array().unwrap().len(), 2);

    let (status, approved) = fixture
        .post(
            &format!("/api/v1/approvals/{second}/decide"),
            json!({"decision": "approve"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(approved["status"], "approved");
    assert_eq!(approved["decision_note"], Value::Null);
    let (_, none) = fixture.get("/api/v1/approvals?status=pending").await;
    assert_eq!(none["pending"], 0);
    assert!(titles(&none).is_empty());
}

#[tokio::test]
async fn invalid_decisions_are_refused_and_change_nothing() {
    let Some(fixture) = admin_fixture().await else {
        return;
    };
    let id = fixture.request("Merge de la PR").await;
    let path = format!("/api/v1/approvals/{id}/decide");
    let (status, _) = fixture.post(&path, json!({"decision": "maybe"})).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = fixture
        .post(
            &path,
            json!({"decision": "approve", "note": "a".repeat(2001)}),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = fixture.get("/api/v1/approvals?status=maybe").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (_, detail) = fixture.get(&format!("/api/v1/approvals/{id}")).await;
    assert_eq!(detail["status"], "pending");
    assert_eq!(fixture.announced(id, "approval.decided").await, 0);
}

#[tokio::test]
async fn only_the_member_who_started_the_run_or_an_admin_decides() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let member = |id: &str, is_admin: bool| Subject {
        id: id.into(),
        organization_id: fixture.organization.id,
        actor: None,
        is_admin,
    };
    let mut asked = Vec::new();
    for _ in 0..2 {
        let (approval, card) = fixture.request_tool_call().await;
        let run = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, created_at) \
             VALUES ($1, $2, $3, 'user-2', 'succeeded', '{agent_task}', now())",
        )
        .bind(run)
        .bind(fixture.organization.id.0)
        .bind(card.0)
        .execute(&fixture.pool)
        .await
        .unwrap();
        sqlx::query("UPDATE approvals SET run_id = $1 WHERE id = $2")
            .bind(run)
            .bind(approval.0)
            .execute(&fixture.pool)
            .await
            .unwrap();
        asked.push(approval);
    }

    let by_another = fixture
        .usecase
        .decide_approval(
            &MockCodeHost::new(),
            member("user-1", false),
            asked[0],
            Verdict::Reject,
            None,
        )
        .await;
    let by_an_admin = fixture
        .usecase
        .decide_approval(
            &MockCodeHost::new(),
            member("user-1", true),
            asked[0],
            Verdict::Reject,
            None,
        )
        .await;
    let by_the_initiator = fixture
        .usecase
        .decide_approval(
            &MockCodeHost::new(),
            member("user-2", false),
            asked[1],
            Verdict::Reject,
            None,
        )
        .await;

    assert!(matches!(by_another, Err(CoreError::Forbidden { .. })));
    assert!(by_an_admin.is_ok());
    assert!(by_the_initiator.is_ok());
}

#[tokio::test]
async fn an_approval_with_no_run_is_decided_by_an_admin_only() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let member = |is_admin: bool| Subject {
        id: "user-1".into(),
        organization_id: fixture.organization.id,
        actor: None,
        is_admin,
    };
    let approval = fixture.request("Sans exécution").await;

    let by_a_member = fixture
        .usecase
        .decide_approval(
            &MockCodeHost::new(),
            member(false),
            approval,
            Verdict::Approve,
            None,
        )
        .await;
    let by_an_admin = fixture
        .usecase
        .decide_approval(
            &MockCodeHost::new(),
            member(true),
            approval,
            Verdict::Approve,
            None,
        )
        .await;

    assert!(matches!(by_a_member, Err(CoreError::Forbidden { .. })));
    assert!(by_an_admin.is_ok());
}

#[tokio::test]
async fn an_approval_of_another_organization_is_a_404() {
    let Some(mine) = admin_fixture().await else {
        return;
    };
    let Some(theirs) = fixture(None).await else {
        return;
    };
    let foreign = theirs.request("Envoi externe").await;
    let path = format!("/api/v1/approvals/{foreign}");
    let (status, _) = mine.get(&path).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = mine
        .post(&format!("{path}/decide"), json!({"decision": "approve"}))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (_, list) = mine.get("/api/v1/approvals").await;
    assert!(titles(&list).is_empty());
    assert_eq!(list["pending"], 0);
    let (_, untouched) = theirs.get(&path).await;
    assert_eq!(untouched["status"], "pending");
}

#[tokio::test]
async fn an_agent_caller_cannot_read_or_decide() {
    let Some(fixture) = fixture(Some("agent:darnold")).await else {
        return;
    };
    let id = fixture.request("Merge de la PR").await;
    let (status, _) = fixture.get("/api/v1/approvals").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = fixture
        .post(
            &format!("/api/v1/approvals/{id}/decide"),
            json!({"decision": "approve"}),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let status: String = sqlx::query_scalar("SELECT status FROM approvals WHERE id = $1")
        .bind(id.0)
        .fetch_one(&fixture.pool)
        .await
        .unwrap();
    assert_eq!(status, "pending");
}

#[tokio::test]
async fn deciding_a_tool_call_says_whether_a_run_resumed_it() {
    let Some(fixture) = admin_fixture().await else {
        return;
    };
    let (approved, _) = fixture.request_tool_call().await;
    let (status, body) = fixture
        .post(
            &format!("/api/v1/approvals/{approved}/decide"),
            json!({"decision": "approve"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "approved");
    assert_eq!(body["resumed_run_id"], Value::Null);
    assert_eq!(body["resume_error"], "the card is not assigned to an agent");
    let (_, detail) = fixture.get(&format!("/api/v1/approvals/{approved}")).await;
    assert_eq!(detail["status"], "approved");
    assert_eq!(detail["resumed_run_id"], Value::Null);
    assert!(detail.get("resume_error").is_none());

    let (rejected, card_id) = fixture.request_tool_call().await;
    let (status, body) = fixture
        .post(
            &format!("/api/v1/approvals/{rejected}/decide"),
            json!({"decision": "reject", "note": "non"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["resume_error"], Value::Null);
    assert_eq!(body["resumed_run_id"], Value::Null);
    let (actor, text): (Option<String>, String) =
        sqlx::query_as("SELECT author_actor, body FROM card_comments WHERE card_id = $1")
            .bind(card_id.0)
            .fetch_one(&fixture.pool)
            .await
            .unwrap();
    assert_eq!(actor.as_deref(), Some("Matos"));
    assert!(text.starts_with("**Demande refusée**"), "{text}");

    let action = fixture.request("Dépassement de budget").await;
    let (_, body) = fixture
        .post(
            &format!("/api/v1/approvals/{action}/decide"),
            json!({"decision": "approve"}),
        )
        .await;
    assert_eq!(body["resume_error"], Value::Null);
    assert_eq!(body["resumed_run_id"], Value::Null);
}

async fn shown(fixture: &Fixture, id: ApprovalId) -> Value {
    fixture.get(&format!("/api/v1/approvals/{id}")).await.1
}

fn member(fixture: &Fixture, id: &str, is_admin: bool) -> Subject {
    Subject {
        id: id.into(),
        organization_id: fixture.organization.id,
        actor: None,
        is_admin,
    }
}

async fn agent(fixture: &Fixture) -> AgentId {
    fixture
        .usecase
        .create_crew_agent(
            member(fixture, "admin-1", true),
            CreateAgent {
                slug: "darnold".into(),
                name: "Darnold".into(),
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
        .unwrap()
        .id
}

fn envelope_body(agent_id: AgentId, member_id: Option<&str>) -> Value {
    json!({
        "agent_id": agent_id,
        "tools": ["mestier__create_order", "gh__*"],
        "max_calls": 2,
        "expires_in_minutes": 60,
        "member_id": member_id,
    })
}

#[tokio::test]
async fn spec_env_4_the_api_lets_a_member_pre_approve_their_own_runs_and_an_admin_anyones() {
    let Some(member_side) = fixture(None).await else {
        return;
    };
    let Some(admin_side) = fixture_as(None, "admin-1", &["matos-admin"], Some(&member_side)).await
    else {
        return;
    };
    let agent_id = agent(&member_side).await;

    let (status, own) = member_side
        .post("/api/v1/approval-envelopes", envelope_body(agent_id, None))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{own}");
    assert_eq!(own["member_id"], "user-1");
    assert_eq!(own["status"], "active");
    assert_eq!(own["max_calls"], 2);
    assert_eq!(own["used_calls"], 0);
    assert_eq!(own["tools"], json!(["mestier__create_order", "gh__*"]));
    assert_eq!(own["created_by"], "user-1");
    assert!(own["expires_at"].is_string());

    let (status, refused) = member_side
        .post(
            "/api/v1/approval-envelopes",
            envelope_body(agent_id, Some("user-2")),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 \
         AND action = 'approval.envelope.manage' AND subject = 'user-1' AND NOT allowed",
    )
    .bind(member_side.organization.id.0)
    .fetch_one(&member_side.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);

    let (status, others) = admin_side
        .post(
            "/api/v1/approval-envelopes",
            envelope_body(agent_id, Some("user-2")),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{others}");
    assert_eq!(others["member_id"], "user-2");
    assert_eq!(others["created_by"], "admin-1");

    let (status, listed) = member_side.get("/api/v1/approval-envelopes").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed["items"].as_array().unwrap().len(), 2);

    let others_path = format!(
        "/api/v1/approval-envelopes/{}",
        others["id"].as_str().unwrap()
    );
    let (status, _) = member_side.call(Method::DELETE, &others_path, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let own_path = format!("/api/v1/approval-envelopes/{}", own["id"].as_str().unwrap());
    let (status, _) = member_side.call(Method::DELETE, &own_path, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = member_side.call(Method::DELETE, &own_path, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = admin_side.call(Method::DELETE, &others_path, None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let unknown = format!("/api/v1/approval-envelopes/{}", Uuid::now_v7());
    let (status, _) = member_side.call(Method::DELETE, &unknown, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (_, active) = member_side.get("/api/v1/approval-envelopes").await;
    assert!(active["items"].as_array().unwrap().is_empty());
    let (_, everything) = member_side
        .get("/api/v1/approval-envelopes?include_inactive=true")
        .await;
    let statuses: Vec<&str> = everything["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["status"].as_str().unwrap())
        .collect();
    assert_eq!(statuses, ["revoked", "revoked"]);
}

#[tokio::test]
async fn the_api_refuses_a_malformed_pre_approval_and_an_agent_caller() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let agent_id = agent(&fixture).await;
    let with = |change: fn(&mut Value)| {
        let mut body = envelope_body(agent_id, None);
        change(&mut body);
        body
    };
    let refused: [Value; 6] = [
        with(|body| body["max_calls"] = json!(0)),
        with(|body| body["max_calls"] = json!(101)),
        with(|body| body["expires_in_minutes"] = json!(1441)),
        with(|body| body["expires_in_minutes"] = json!(0)),
        with(|body| body["tools"] = json!([])),
        with(|body| body["tools"] = json!(["*"])),
    ];
    for body in refused {
        let (status, answer) = fixture
            .post("/api/v1/approval-envelopes", body.clone())
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body} {answer}");
    }
    let (status, _) = fixture
        .post(
            "/api/v1/approval-envelopes",
            envelope_body(AgentId::new(), None),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let Some(agent_caller) = fixture_as(Some("agent:darnold"), "user-1", &[], Some(&fixture)).await
    else {
        return;
    };
    let (status, _) = agent_caller.get("/api/v1/approval-envelopes").await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = agent_caller
        .post("/api/v1/approval-envelopes", envelope_body(agent_id, None))
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn spec_env_6_a_decision_on_an_expired_approval_answers_409() {
    let Some(fixture) = admin_fixture().await else {
        return;
    };
    let agent_id = agent(&fixture).await;
    let asked = Utc::now() - Duration::days(7) - Duration::minutes(1);
    let mut approval = Approval::tool_call(
        fixture.organization.id,
        (agent_id, "Darnold"),
        CardId::new(),
        RunId::new(),
        "mestier__create_order",
        &json!({}),
        asked,
    );
    approval.card_id = None;
    approval.run_id = None;
    let approval = fixture.usecase.request_approval(approval).await.unwrap();
    let path = format!("/api/v1/approvals/{}", approval.id);
    let (_, before) = fixture.get(&path).await;
    assert_eq!(before["status"], "pending");

    let swept = fixture.usecase.sweep_approvals(Utc::now()).await.unwrap();

    assert!(swept >= 1);
    let (_, after) = fixture.get(&path).await;
    assert_eq!(after["status"], "expired");
    assert_eq!(after["decided_by"], Value::Null);
    let (status, _) = fixture
        .post(&format!("{path}/decide"), json!({"decision": "approve"}))
        .await;
    assert_eq!(status, StatusCode::CONFLICT);
    let (_, pending) = fixture.get("/api/v1/approvals?status=pending").await;
    assert_eq!(pending["pending"], 0);
}

#[tokio::test]
async fn spec_env_9_an_approval_says_what_approving_it_will_do_and_when_it_expires() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (call, card_id) = fixture.request_tool_call().await;
    let run = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, created_at) \
         VALUES ($1, $2, $3, 'user-1', 'succeeded', '{agent_task}', now())",
    )
    .bind(run)
    .bind(fixture.organization.id.0)
    .bind(card_id.0)
    .execute(&fixture.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE approvals SET run_id = $1 WHERE id = $2")
        .bind(run)
        .bind(call.0)
        .execute(&fixture.pool)
        .await
        .unwrap();
    let (loose_call, _) = fixture.request_tool_call().await;
    let mut plan = Approval::repository_change(
        fixture.organization.id,
        (AgentId::new(), "Darnold"),
        card_id,
        RunId::new(),
        &matos_core::domain::approval::PlannedChange {
            repository: "Hypolia/lobby".into(),
            base_branch: "main".into(),
            extra_repositories: vec![],
            plan: "- x".into(),
        },
        Utc::now(),
    );
    plan.requested_by_agent_id = None;
    plan.run_id = None;
    let plan = fixture.usecase.request_approval(plan).await.unwrap();
    let action = fixture.request("Dépassement de budget").await;

    let call = shown(&fixture, call).await;
    assert_eq!(call["on_approve"], "resume_run");
    assert_eq!(
        shown(&fixture, loose_call).await["on_approve"],
        "record_only"
    );
    assert_eq!(shown(&fixture, plan.id).await["on_approve"], "apply_plan");
    assert_eq!(shown(&fixture, action).await["on_approve"], "record_only");
    let expires: chrono::DateTime<Utc> = call["expires_at"].as_str().unwrap().parse().unwrap();
    let created: chrono::DateTime<Utc> = call["created_at"].as_str().unwrap().parse().unwrap();
    assert_eq!(expires - created, Duration::days(7));
}

fn admin(fixture: &Fixture) -> Subject {
    Subject {
        id: "user-1".into(),
        organization_id: fixture.organization.id,
        actor: None,
        is_admin: true,
    }
}

#[tokio::test]
async fn approving_an_issue_proposal_opens_each_issue_and_says_so_on_the_card() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (approval, card) = fixture.request_issue_proposal("user-2").await;
    let mut host = MockCodeHost::new();
    host.expect_create_issue().times(2).returning(
        |_, installation, repository, title, _, author| {
            assert_eq!(installation, 4242);
            assert!(author.is_none());
            let url = format!("https://github.com/{repository}/issues/1");
            assert!(title.starts_with("Fuite"));
            Box::pin(std::future::ready(if repository.name() == "web" {
                Ok(url)
            } else {
                Err(CoreError::Invalid("boom".into()))
            }))
        },
    );

    let decided = fixture
        .usecase
        .decide_approval(&host, admin(&fixture), approval, Verdict::Approve, None)
        .await
        .unwrap();

    assert_eq!(decided.approval.status, ApprovalStatus::Approved);
    let posted = fixture.card_comments(card).await;
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].0.as_deref(), Some("Matos"));
    assert!(
        posted[0]
            .1
            .contains("- acme/web : https://github.com/acme/web/issues/1")
    );
    assert!(posted[0].1.contains("- acme/api : non créée (boom)"));
}

#[tokio::test]
async fn rejecting_an_issue_proposal_opens_nothing_and_notes_it() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (approval, card) = fixture.request_issue_proposal("user-2").await;
    let mut host = MockCodeHost::new();
    host.expect_create_issue().never();

    let decided = fixture
        .usecase
        .decide_approval(&host, admin(&fixture), approval, Verdict::Reject, None)
        .await
        .unwrap();

    assert_eq!(decided.approval.status, ApprovalStatus::Rejected);
    let posted = fixture.card_comments(card).await;
    assert_eq!(posted.len(), 1);
    assert!(posted[0].1.starts_with("**Issues refusées**"));
}

#[tokio::test]
async fn a_member_who_did_not_start_the_run_cannot_decide_its_issue_proposal() {
    let Some(fixture) = fixture(None).await else {
        return;
    };
    let (approval, card) = fixture.request_issue_proposal("user-2").await;
    let mut host = MockCodeHost::new();
    host.expect_create_issue().never();
    let other = Subject {
        id: "user-3".into(),
        organization_id: fixture.organization.id,
        actor: None,
        is_admin: false,
    };

    let refused = fixture
        .usecase
        .decide_approval(&host, other, approval, Verdict::Approve, None)
        .await;

    assert!(matches!(refused, Err(CoreError::Forbidden { .. })));
    assert!(fixture.card_comments(card).await.is_empty());
}
