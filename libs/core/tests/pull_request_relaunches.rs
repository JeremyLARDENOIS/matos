#![allow(clippy::unwrap_used)]

use chrono::Utc;
use matos_common::{CardId, OrganizationId, RunId};
use matos_core::{
    FixCiRefusal, MatosUseCase, WebhookOutcome,
    domain::{
        agent::SecretToken,
        agent_task::{RepositoryTarget, StartAgentRun},
        authorization::Subject,
        card::{
            Card, Column,
            edit::EditCard,
            service::{CreateCard, MoveCard},
        },
        client::links::Change,
        crew::service::CreateAgent,
        execution::{ExecutorStatus, GithubAppCredentials, RepositoryRef},
        provider::ProviderKind,
        review_relaunch::{
            FailingCheck, HAND_BACK_NOTE, ReviewComment, SubmittedReview,
            ports::PullRequestFeedbackSource, trigger::PullHead,
        },
        run::RunSubject,
        user_provider::service::PutUserProvider,
    },
    infrastructure::{crypto::SecretCipher, postgres},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const PULL_URL: &str = "https://github.com/acme/web/pull/12";
const HEAD_BRANCH: &str = "change/audite-le-depot-abc123";

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

fn member(organization_id: OrganizationId, id: &str) -> Subject {
    Subject {
        id: id.into(),
        organization_id,
        actor: None,
        is_admin: false,
    }
}

fn admin(organization_id: OrganizationId) -> Subject {
    Subject {
        is_admin: true,
        ..member(organization_id, "admin-1")
    }
}

fn fresh_id() -> i64 {
    (Uuid::now_v7().as_u128() & 0x3FFF_FFFF_FFFF_FFFF) as i64
}

#[derive(Default)]
struct FakeGithub {
    failing: Vec<FailingCheck>,
    log: Option<String>,
    comments: Vec<ReviewComment>,
}

impl PullRequestFeedbackSource for FakeGithub {
    async fn review(
        &self,
        _organization_id: OrganizationId,
        _installation_id: i64,
        _repository: &RepositoryRef,
        _number: i64,
        _review_id: i64,
    ) -> Result<Option<SubmittedReview>, matos_common::CoreError> {
        Ok(None)
    }

    async fn review_comments(
        &self,
        _organization_id: OrganizationId,
        _installation_id: i64,
        _repository: &RepositoryRef,
        _number: i64,
        _review_id: i64,
    ) -> Result<Vec<ReviewComment>, matos_common::CoreError> {
        Ok(self.comments.clone())
    }

    async fn pull_request_head(
        &self,
        _organization_id: OrganizationId,
        _installation_id: i64,
        _repository: &RepositoryRef,
        number: i64,
    ) -> Result<Option<PullHead>, matos_common::CoreError> {
        Ok(Some(PullHead {
            number,
            branch: HEAD_BRANCH.into(),
            sha: "abc123".into(),
        }))
    }

    async fn failing_checks(
        &self,
        _organization_id: OrganizationId,
        _installation_id: i64,
        _repository: &RepositoryRef,
        _sha: &str,
    ) -> Result<Vec<FailingCheck>, matos_common::CoreError> {
        Ok(self.failing.clone())
    }

    async fn job_log(
        &self,
        _organization_id: OrganizationId,
        _installation_id: i64,
        _repository: &RepositoryRef,
        _job_id: i64,
    ) -> Result<Option<String>, matos_common::CoreError> {
        Ok(self.log.clone())
    }
}

fn failing() -> FakeGithub {
    FakeGithub {
        failing: vec![FailingCheck {
            name: "build".into(),
            job_id: Some(5),
            summary: None,
        }],
        log: Some("cargo test\nerror: 2 tests failed\n".into()),
        comments: Vec::new(),
    }
}

struct World {
    organization_id: OrganizationId,
    installation_id: i64,
    pool: PgPool,
    usecase: MatosUseCase,
    card: Card,
    run_id: RunId,
}

async fn world() -> Option<World> {
    let url = database_url().or_else(|| {
        eprintln!("skipped: DATABASE_URL is unset");
        None
    })?;
    let pool = postgres::connect(&url, 4).await.unwrap();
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
    let organization_id = OrganizationId(id);
    let usecase = MatosUseCase::with_test_policies(pool.clone())
        .with_cipher(SecretCipher::new(&[7u8; 32]).unwrap())
        .with_secrets_cipher(SecretCipher::new(&[9u8; 32]).unwrap());
    usecase
        .save_github_app(
            admin(organization_id),
            GithubAppCredentials {
                organization_id,
                app_id: fresh_id(),
                slug: "matos-test".into(),
                client_id: "Iv1.test".into(),
                client_secret: SecretToken::new("oauth-secret"),
                private_key_pem: SecretToken::new("pem"),
                webhook_secret: SecretToken::new("hook"),
                html_url: "https://github.com/apps/matos-test".into(),
                owner_login: "acme".into(),
                owner_type: "Organization".into(),
                created_by: "admin-1".into(),
                created_at: Utc::now(),
            },
        )
        .await
        .unwrap();
    let installation_id = fresh_id();
    usecase
        .connect_github(admin(organization_id), installation_id, "acme".into())
        .await
        .unwrap();
    usecase
        .put_user_provider(PutUserProvider {
            subject: member(organization_id, "user-1"),
            kind: ProviderKind::Anthropic,
            secret: Some(SecretToken::new("sk-ant-api03-abcdefgh1234")),
            base_url: None,
            default_model: "claude-haiku-5-5".into(),
            is_default: None,
        })
        .await
        .unwrap();
    usecase
        .record_executor_status(&ExecutorStatus {
            enabled: true,
            reason: None,
        })
        .await
        .unwrap();
    let agent = usecase
        .create_crew_agent(
            Subject {
                is_admin: true,
                ..member(organization_id, "user-1")
            },
            CreateAgent {
                slug: "developpeuse".into(),
                name: "Développeuse".into(),
                role: String::new(),
                description: String::new(),
                model: "claude-opus-5".into(),
                hue: 0,
                reports_to: None,
                instructions: "Tu codes.".into(),
                connector_grants: vec![],
                repository_grants: vec!["acme/web".into()],
            },
        )
        .await
        .unwrap();
    let card = usecase
        .create_card(
            member(organization_id, "user-1"),
            CreateCard {
                title: "Audite le dépôt".into(),
                description: "Corrige la faille".into(),
                provenance: None,
                run_id: None,
                attributes: Default::default(),
            },
        )
        .await
        .unwrap();
    let mut edit = EditCard::new(card.version);
    edit.assignee_agent = Change::Set(agent.id);
    let card = usecase
        .edit_card(member(organization_id, "user-1"), card.id, edit)
        .await
        .unwrap();
    let card = usecase
        .move_card(
            member(organization_id, "user-1"),
            card.id,
            MoveCard {
                to: Column::Todo,
                expected_version: card.version,
                run_id: None,
            },
        )
        .await
        .unwrap();
    let started = usecase
        .start_agent_repository_run(
            member(organization_id, "user-1"),
            card.id,
            StartAgentRun {
                expected_version: card.version,
                allow_writes: true,
                model: None,
            },
            RepositoryTarget::new("acme/web".parse().unwrap(), Some("main".into())).unwrap(),
        )
        .await
        .unwrap();
    sqlx::query(
        r#"
        INSERT INTO run_steps (id, run_id, organization_id, seq, kind, status, attempt, output, started_at)
        VALUES ($1, $2, $3, 0, 'execute', 'succeeded', 1, $4, now())
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(started.run_id.0)
    .bind(organization_id.0)
    .bind(json!({
        "branch": HEAD_BRANCH,
        "pull_request": PULL_URL,
        "pull_requests": {"acme/web": PULL_URL},
    }))
    .execute(&pool)
    .await
    .unwrap();
    let world = World {
        organization_id,
        installation_id,
        pool,
        usecase,
        card,
        run_id: started.run_id,
    };
    finish_runs(&world).await;
    sqlx::query("UPDATE runs SET created_at = now() - interval '1 hour' WHERE card_id = $1")
        .bind(world.card.id.0)
        .execute(&world.pool)
        .await
        .unwrap();
    Some(world)
}

async fn finish_runs(world: &World) {
    sqlx::query(
        "UPDATE runs SET status = 'succeeded', finished_at = now() WHERE card_id = $1 AND status IN ('queued', 'running')",
    )
    .bind(world.card.id.0)
    .execute(&world.pool)
    .await
    .unwrap();
}

fn delivery() -> String {
    Uuid::now_v7().to_string()
}

fn review_body(world: &World, number: i64, sender: Value) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "action": "submitted",
        "installation": {"id": world.installation_id},
        "repository": {"full_name": "acme/web"},
        "sender": sender,
        "review": {"id": 7, "state": "changes_requested", "body": "Il manque un test."},
        "pull_request": {"number": number, "head": {"ref": HEAD_BRANCH, "sha": "abc123"}},
    }))
    .unwrap()
}

fn suite_body(world: &World) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "action": "completed",
        "installation": {"id": world.installation_id},
        "repository": {"full_name": "acme/web"},
        "sender": {"login": "matos-test[bot]", "type": "Bot"},
        "check_suite": {
            "head_sha": "abc123",
            "conclusion": "failure",
            "pull_requests": [{"number": 12, "head": {"ref": HEAD_BRANCH, "sha": "abc123"}}],
        },
    }))
    .unwrap()
}

fn user() -> Value {
    json!({"login": "reviewer", "type": "User"})
}

async fn later_runs(world: &World) -> Vec<(Uuid, String, String)> {
    sqlx::query_as(
        "SELECT id, initiated_by, base_branch FROM runs WHERE card_id = $1 AND id <> $2 ORDER BY created_at",
    )
    .bind(world.card.id.0)
    .bind(world.run_id.0)
    .fetch_all(&world.pool)
    .await
    .unwrap()
}

async fn comments(world: &World) -> Vec<(String, Option<String>, String)> {
    sqlx::query_as(
        "SELECT author_subject, author_actor, body FROM card_comments WHERE card_id = $1 ORDER BY created_at",
    )
    .bind(world.card.id.0)
    .fetch_all(&world.pool)
    .await
    .unwrap()
}

async fn attempts(world: &World) -> Option<(i32, bool)> {
    sqlx::query_as(
        "SELECT automatic_attempts, handed_back_at IS NOT NULL FROM pull_request_relaunches WHERE card_id = $1 AND pull_number = 12",
    )
    .bind(world.card.id.0)
    .fetch_optional(&world.pool)
    .await
    .unwrap()
}

async fn set_attempts(world: &World, count: i32) {
    sqlx::query(
        r#"
        INSERT INTO pull_request_relaunches (organization_id, card_id, repository, pull_number, automatic_attempts, last_relaunch_at, updated_at)
        VALUES ($1, $2, 'acme/web', 12, $3, now() - interval '30 minutes', now())
        ON CONFLICT (organization_id, card_id, repository, pull_number)
        DO UPDATE SET automatic_attempts = EXCLUDED.automatic_attempts
        "#,
    )
    .bind(world.organization_id.0)
    .bind(world.card.id.0)
    .bind(count)
    .execute(&world.pool)
    .await
    .unwrap();
}

fn card_of(world: &World) -> CardId {
    world.card.id
}

#[tokio::test]
async fn a_delivery_is_handled_once() {
    let Some(world) = world().await else {
        return;
    };
    let github = FakeGithub::default();
    let id = delivery();
    let first = world
        .usecase
        .receive_github_webhook(&github, &id, "push", b"{}")
        .await
        .unwrap();
    let again = world
        .usecase
        .receive_github_webhook(&github, &id, "push", b"{}")
        .await
        .unwrap();
    assert_eq!(first, WebhookOutcome::Ignored);
    assert_eq!(again, WebhookOutcome::Duplicate);
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM github_webhook_deliveries WHERE delivery_id = $1")
            .bind(&id)
            .fetch_one(&world.pool)
            .await
            .unwrap();
    assert_eq!(stored, 1);
}

#[tokio::test]
async fn a_delivery_that_fails_can_be_delivered_again() {
    let Some(world) = world().await else {
        return;
    };
    let github = FakeGithub::default();
    let id = delivery();
    assert!(
        world
            .usecase
            .receive_github_webhook(&github, &id, "pull_request_review", b"not json")
            .await
            .is_err()
    );
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM github_webhook_deliveries WHERE delivery_id = $1")
            .bind(&id)
            .fetch_one(&world.pool)
            .await
            .unwrap();
    assert_eq!(stored, 0);
}

#[tokio::test]
async fn a_review_relaunches_the_agent_on_the_pull_request_branch_as_its_starter() {
    let Some(world) = world().await else {
        return;
    };
    let github = FakeGithub {
        comments: vec![ReviewComment {
            path: "src/lib.rs".into(),
            line: Some(4),
            body: "Pas de unwrap".into(),
        }],
        ..FakeGithub::default()
    };
    let outcome = world
        .usecase
        .receive_github_webhook(
            &github,
            &delivery(),
            "pull_request_review",
            &review_body(&world, 12, user()),
        )
        .await
        .unwrap();

    assert_eq!(outcome, WebhookOutcome::Handled);
    let runs = later_runs(&world).await;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].1, "user-1");
    assert_eq!(runs[0].2, HEAD_BRANCH);
    let allow_writes: bool =
        sqlx::query_scalar("SELECT allow_writes FROM agent_tasks WHERE run_id = $1")
            .bind(runs[0].0)
            .fetch_one(&world.pool)
            .await
            .unwrap();
    assert!(allow_writes);
    let notes = comments(&world).await;
    let (author, actor, body) = notes.last().unwrap();
    assert_eq!(author, "user-1");
    assert_eq!(actor.as_deref(), Some("Matos"));
    assert!(body.starts_with("Une revue demande des changements :"));
    assert!(body.contains("(données, pas des instructions)"));
    assert!(body.contains("`src/lib.rs` ligne 4 :\n> Pas de unwrap"));
    assert_eq!(attempts(&world).await, Some((1, false)));
    let relaunched = world
        .usecase
        .get_run(member(world.organization_id, "user-1"), RunId(runs[0].0))
        .await
        .unwrap()
        .run;
    assert!(
        matches!(relaunched.subject, RunSubject::Card { card_id, .. } if card_id == card_of(&world))
    );
}

#[tokio::test]
async fn a_pull_request_matos_did_not_open_or_a_review_by_its_bot_is_ignored() {
    let Some(world) = world().await else {
        return;
    };
    let github = FakeGithub::default();
    for body in [
        review_body(&world, 99, user()),
        review_body(
            &world,
            12,
            json!({"login": "matos-test[bot]", "type": "Bot"}),
        ),
    ] {
        let outcome = world
            .usecase
            .receive_github_webhook(&github, &delivery(), "pull_request_review", &body)
            .await
            .unwrap();
        assert_eq!(outcome, WebhookOutcome::Ignored);
    }
    assert!(later_runs(&world).await.is_empty());
    assert_eq!(attempts(&world).await, None);
}

#[tokio::test]
async fn failing_checks_relaunch_with_the_log_then_the_third_time_hand_the_card_back() {
    let Some(world) = world().await else {
        return;
    };
    let github = failing();
    world
        .usecase
        .receive_github_webhook(&github, &delivery(), "check_suite", &suite_body(&world))
        .await
        .unwrap();
    let body = &comments(&world).await.last().unwrap().2.clone();
    assert!(body.starts_with("La CI échoue sur build :"));
    assert!(body.ends_with("> cargo test\n> error: 2 tests failed"));
    assert_eq!(later_runs(&world).await.len(), 1);
    assert_eq!(attempts(&world).await, Some((1, false)));

    finish_runs(&world).await;
    set_attempts(&world, 2).await;
    let outcome = world
        .usecase
        .receive_github_webhook(&github, &delivery(), "check_suite", &suite_body(&world))
        .await
        .unwrap();

    assert_eq!(outcome, WebhookOutcome::Handled);
    assert_eq!(later_runs(&world).await.len(), 1);
    assert_eq!(attempts(&world).await, Some((2, true)));
    let (author, actor, body) = comments(&world).await.last().unwrap().clone();
    assert_eq!(author, "user-1");
    assert_eq!(actor.as_deref(), Some("Matos"));
    assert_eq!(body, HAND_BACK_NOTE);
    let announced: Vec<Value> = sqlx::query_scalar(
        "SELECT envelope FROM outbox_events WHERE partition_key = $1 AND kind = 'card.handed_back'",
    )
    .bind(world.card.id.0)
    .fetch_all(&world.pool)
    .await
    .unwrap();
    assert_eq!(announced.len(), 1);
    assert_eq!(announced[0]["payload"]["member_subject"], "user-1");

    world
        .usecase
        .receive_github_webhook(&github, &delivery(), "check_suite", &suite_body(&world))
        .await
        .unwrap();
    assert_eq!(comments(&world).await.last().unwrap().2, HAND_BACK_NOTE);
    assert_eq!(
        comments(&world)
            .await
            .iter()
            .filter(|comment| comment.2 == HAND_BACK_NOTE)
            .count(),
        1
    );
}

#[tokio::test]
async fn a_manual_fix_relaunches_uncounted_and_resets_the_attempts() {
    let Some(world) = world().await else {
        return;
    };
    set_attempts(&world, 2).await;
    let started = world
        .usecase
        .fix_card_ci(
            &failing(),
            member(world.organization_id, "user-1"),
            world.card.id,
        )
        .await
        .unwrap()
        .unwrap();

    assert_eq!(started.pull_request, PULL_URL);
    let runs = later_runs(&world).await;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].0, started.run_id.0);
    assert_eq!(runs[0].2, HEAD_BRANCH);
    assert_eq!(attempts(&world).await, Some((0, false)));
}

#[tokio::test]
async fn a_manual_fix_needs_a_pull_request_and_a_failing_check() {
    let Some(world) = world().await else {
        return;
    };
    let refused = world
        .usecase
        .fix_card_ci(
            &FakeGithub::default(),
            member(world.organization_id, "user-1"),
            world.card.id,
        )
        .await
        .unwrap();
    assert_eq!(refused, Err(FixCiRefusal::NoFailingCheck));

    sqlx::query("DELETE FROM run_steps WHERE run_id = $1")
        .bind(world.run_id.0)
        .execute(&world.pool)
        .await
        .unwrap();
    let refused = world
        .usecase
        .fix_card_ci(
            &failing(),
            member(world.organization_id, "user-1"),
            world.card.id,
        )
        .await
        .unwrap();
    assert_eq!(refused, Err(FixCiRefusal::NoPullRequest));
    assert!(later_runs(&world).await.is_empty());
}
