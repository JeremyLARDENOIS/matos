#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};

use axum::{Json, Router, routing::post};
use chrono::{Duration, Utc};
use matos_auth::{AcceptedClients, FerrisKeyVerifier};
use matos_common::{ApprovalId, OrganizationId};
use matos_core::{
    MatosUseCase,
    domain::{
        agent::SecretToken,
        approval::{Approval, ApprovalKind, ApprovalStatus},
        authorization::Subject,
        notification::{SettingsUpdate, slack::sign},
    },
    infrastructure::{notification::SlackInteractivity, postgres},
};
use matos_github::{GithubApps, GithubBases};
use matos_handlers::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use tokio::net::TcpListener;
use uuid::Uuid;

const SECRET: &str = "slack-signing-secret";
const PATH: &str = "/api/v1/slack/interactions";

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

type Replies = Arc<Mutex<Vec<Value>>>;

struct Fixture {
    pool: PgPool,
    usecase: MatosUseCase,
    organization_id: OrganizationId,
    base: String,
    hooks: String,
    replies: Replies,
}

async fn serve(app: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

async fn slack_hooks() -> (String, Replies) {
    let replies = Replies::default();
    let sink = Arc::clone(&replies);
    let app = Router::new().route(
        "/actions/{id}",
        post(move |Json(body): Json<Value>| {
            let sink = Arc::clone(&sink);
            async move {
                sink.lock().unwrap().push(body);
                "ok"
            }
        }),
    );
    (serve(app).await, replies)
}

async fn setup(configured: bool) -> Option<Fixture> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 3).await.unwrap();
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(format!("test-{}", id.simple()))
    .bind(format!("http://idp.test/realms/{id}"))
    .execute(&pool)
    .await
    .unwrap();
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    let state = AppState {
        usecase: usecase.clone(),
        verifier: FerrisKeyVerifier::new(AcceptedClients::new(["matos-console"])),
        delegation: None,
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
    let (hooks, replies) = slack_hooks().await;
    let slack = configured
        .then(|| SlackInteractivity::with_hooks_origin(SecretToken::new(SECRET), &hooks).unwrap());
    let app: Router = matos_handlers_approvals::slack_router(github, slack).with_state(state);
    Some(Fixture {
        base: serve(app).await,
        pool,
        usecase,
        organization_id: OrganizationId(id),
        hooks,
        replies,
    })
}

fn slack_user() -> String {
    format!(
        "U{}",
        &Uuid::now_v7().simple().to_string().to_uppercase()[22..32]
    )
}

impl Fixture {
    async fn member(&self, subject: &str, name: &str, slack_user: &str) {
        sqlx::query(
            "INSERT INTO members (organization_id, subject, name, last_seen_at) VALUES ($1, $2, $3, now())",
        )
        .bind(self.organization_id.0)
        .bind(subject)
        .bind(name)
        .execute(&self.pool)
        .await
        .unwrap();
        self.usecase
            .update_notification_settings(
                Subject {
                    id: subject.into(),
                    organization_id: self.organization_id,
                    actor: None,
                    is_admin: false,
                },
                SettingsUpdate {
                    email: None,
                    email_enabled: false,
                    slack_user_id: Some(slack_user.into()),
                    slack_enabled: true,
                    notify_approvals: true,
                    notify_questions: true,
                    notify_failed_runs: true,
                    include_content: false,
                },
            )
            .await
            .unwrap();
    }

    async fn approval_started_by(&self, initiator: &str) -> ApprovalId {
        let card_id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO cards (id, organization_id, title, description, \"column\", created_by_subject, version, created_at, updated_at) \
             VALUES ($1, $2, 'Facture', '', 'in_progress', $3, 1, now(), now())",
        )
        .bind(card_id)
        .bind(self.organization_id.0)
        .bind(initiator)
        .execute(&self.pool)
        .await
        .unwrap();
        let run_id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, created_at) \
             VALUES ($1, $2, $3, $4, 'succeeded', '{agent_task}', now())",
        )
        .bind(run_id)
        .bind(self.organization_id.0)
        .bind(card_id)
        .bind(initiator)
        .execute(&self.pool)
        .await
        .unwrap();
        self.usecase
            .request_approval(Approval {
                id: ApprovalId::new(),
                organization_id: self.organization_id,
                kind: ApprovalKind::AgentAction,
                title: "Envoyer la facture".into(),
                detail: json!({"reason": "facture"}),
                requested_by_agent_id: None,
                card_id: Some(matos_common::CardId(card_id)),
                run_id: Some(matos_common::RunId(run_id)),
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
            .unwrap()
            .id
    }

    fn click(&self, user: &str, action: &str, approval: ApprovalId) -> Vec<u8> {
        let payload = json!({
            "type": "block_actions",
            "user": {"id": user},
            "response_url": format!("{}/actions/1", self.hooks),
            "actions": [{"action_id": action, "value": approval.0.to_string(), "type": "button"}],
        });
        url::form_urlencoded::Serializer::new(String::new())
            .append_pair("payload", &payload.to_string())
            .finish()
            .into_bytes()
    }

    async fn send(&self, body: Vec<u8>, timestamp: i64, signature: Option<String>) -> u16 {
        let timestamp = timestamp.to_string();
        let signature = signature.unwrap_or_else(|| sign(SECRET.as_bytes(), &timestamp, &body));
        reqwest::Client::new()
            .post(format!("{}{PATH}", self.base))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("x-slack-request-timestamp", timestamp)
            .header("x-slack-signature", signature)
            .body(body)
            .send()
            .await
            .unwrap()
            .status()
            .as_u16()
    }

    async fn signed(&self, body: Vec<u8>) -> u16 {
        self.send(body, Utc::now().timestamp(), None).await
    }

    async fn status(&self, approval: ApprovalId) -> (String, Option<String>) {
        sqlx::query_as("SELECT status, decided_by FROM approvals WHERE id = $1")
            .bind(approval.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    fn replies(&self) -> Vec<Value> {
        self.replies.lock().unwrap().clone()
    }
}

#[tokio::test]
async fn a_request_without_a_valid_signature_is_refused() {
    let Some(fixture) = setup(true).await else {
        return;
    };
    let user = slack_user();
    fixture.member("claire", "Claire", &user).await;
    let approval = fixture.approval_started_by("claire").await;
    let body = fixture.click(&user, "approve", approval);
    let now = Utc::now().timestamp();

    assert_eq!(
        fixture
            .send(
                body.clone(),
                now,
                Some(sign(b"wrong", &now.to_string(), &body))
            )
            .await,
        401
    );
    assert_eq!(
        fixture.send(body.clone(), now, Some("v0=00".into())).await,
        401
    );
    assert_eq!(fixture.send(body.clone(), now - 600, None).await, 401);
    let unsigned = reqwest::Client::new()
        .post(format!("{}{PATH}", fixture.base))
        .body(body)
        .send()
        .await
        .unwrap();
    assert_eq!(unsigned.status(), 401);
    assert_eq!(fixture.status(approval).await.0, "pending");
    assert!(fixture.replies().is_empty());
}

#[tokio::test]
async fn an_unknown_slack_user_gets_an_ephemeral_message_and_nothing_is_decided() {
    let Some(fixture) = setup(true).await else {
        return;
    };
    fixture.member("claire", "Claire", &slack_user()).await;
    let approval = fixture.approval_started_by("claire").await;

    let status = fixture
        .signed(fixture.click(&slack_user(), "approve", approval))
        .await;

    assert_eq!(status, 200);
    assert_eq!(fixture.status(approval).await.0, "pending");
    let replies = fixture.replies();
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0]["response_type"], "ephemeral");
    assert_eq!(replies[0]["replace_original"], false);
    assert!(
        replies[0]["text"]
            .as_str()
            .unwrap()
            .contains("ompte non relié")
    );
}

#[tokio::test]
async fn approve_decides_the_approval_as_the_linked_member() {
    let Some(fixture) = setup(true).await else {
        return;
    };
    let user = slack_user();
    fixture.member("claire", "Claire Martin", &user).await;
    let approval = fixture.approval_started_by("claire").await;

    assert_eq!(
        fixture
            .signed(fixture.click(&user, "approve", approval))
            .await,
        200
    );

    assert_eq!(
        fixture.status(approval).await,
        ("approved".to_owned(), Some("claire".to_owned()))
    );
    let replies = fixture.replies();
    assert_eq!(replies[0]["replace_original"], true);
    assert_eq!(replies[0]["text"], "Approuvé par Claire Martin");

    assert_eq!(
        fixture
            .signed(fixture.click(&user, "refuse", approval))
            .await,
        200
    );
    assert_eq!(fixture.status(approval).await.0, "approved");
    assert_eq!(
        fixture.replies()[1]["text"],
        "Cette validation n'attend plus de décision."
    );
}

#[tokio::test]
async fn refuse_rejects_the_approval() {
    let Some(fixture) = setup(true).await else {
        return;
    };
    let user = slack_user();
    fixture.member("claire", "Claire", &user).await;
    let approval = fixture.approval_started_by("claire").await;

    fixture
        .signed(fixture.click(&user, "refuse", approval))
        .await;

    assert_eq!(
        fixture.status(approval).await,
        ("rejected".to_owned(), Some("claire".to_owned()))
    );
    assert_eq!(fixture.replies()[0]["text"], "Refusé par Claire");
}

#[tokio::test]
async fn a_decision_that_needs_a_role_is_sent_back_to_the_console() {
    let Some(fixture) = setup(true).await else {
        return;
    };
    let user = slack_user();
    fixture.member("malik", "Malik", &user).await;
    let approval = fixture.approval_started_by("claire").await;

    fixture
        .signed(fixture.click(&user, "approve", approval))
        .await;

    assert_eq!(fixture.status(approval).await.0, "pending");
    let replies = fixture.replies();
    assert_eq!(replies[0]["response_type"], "ephemeral");
    assert!(replies[0]["text"].as_str().unwrap().contains("console"));
}

#[tokio::test]
async fn a_member_linked_in_another_organization_cannot_decide_here() {
    let Some(fixture) = setup(true).await else {
        return;
    };
    let Some(other) = setup(true).await else {
        return;
    };
    let user = slack_user();
    other.member("claire", "Claire", &user).await;
    let approval = fixture.approval_started_by("claire").await;

    fixture
        .signed(fixture.click(&user, "approve", approval))
        .await;

    assert_eq!(fixture.status(approval).await.0, "pending");
    assert_eq!(fixture.replies()[0]["response_type"], "ephemeral");
}

#[tokio::test]
async fn a_response_url_outside_slack_is_refused_before_deciding() {
    let Some(fixture) = setup(true).await else {
        return;
    };
    let user = slack_user();
    fixture.member("claire", "Claire", &user).await;
    let approval = fixture.approval_started_by("claire").await;
    let payload = json!({
        "type": "block_actions",
        "user": {"id": user},
        "response_url": "http://169.254.169.254/latest/meta-data",
        "actions": [{"action_id": "approve", "value": approval.0.to_string()}],
    });
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("payload", &payload.to_string())
        .finish()
        .into_bytes();

    assert_eq!(fixture.signed(body).await, 422);
    assert_eq!(fixture.status(approval).await.0, "pending");
}

#[tokio::test]
async fn the_open_button_is_acknowledged_without_action() {
    let Some(fixture) = setup(true).await else {
        return;
    };
    let payload = json!({
        "type": "block_actions",
        "user": {"id": slack_user()},
        "actions": [{"action_id": "open"}],
    });
    let body = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("payload", &payload.to_string())
        .finish()
        .into_bytes();
    assert_eq!(fixture.signed(body).await, 200);
    assert!(fixture.replies().is_empty());
}

#[tokio::test]
async fn a_body_over_64_kib_is_refused() {
    let Some(fixture) = setup(true).await else {
        return;
    };
    let body = format!("payload={}", "a".repeat(65 * 1024)).into_bytes();
    assert_eq!(fixture.signed(body).await, 413);
}

#[tokio::test]
async fn without_slack_the_route_is_not_found() {
    let Some(fixture) = setup(false).await else {
        return;
    };
    let body = b"payload=%7B%7D".to_vec();
    assert_eq!(fixture.signed(body).await, 404);
}
