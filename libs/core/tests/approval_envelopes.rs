#![allow(clippy::unwrap_used)]

use chrono::{Duration, Utc};
use matos_common::{AgentId, ApprovalEnvelopeId, CardId, CoreError, OrganizationId, RunId};
use matos_core::{
    MatosUseCase,
    domain::{
        approval::{
            Approval,
            envelope::{EnvelopeLimits, ToolPattern},
            service::{EnvelopedCall, NewEnvelope},
        },
        authorization::Subject,
        card::service::CreateCard,
        crew::service::CreateAgent,
        execution::{
            DraftPullRequest, PullRequestUrl, RepositoryIssue, RepositoryListing, RepositoryRef,
            ports::CodeHost,
        },
    },
    infrastructure::postgres,
};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const TOOL: &str = "mestier__create_order";

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

struct World {
    pool: PgPool,
    usecase: MatosUseCase,
    organization_id: OrganizationId,
    agent_id: AgentId,
    card_id: CardId,
    run_id: RunId,
}

async fn setup() -> Option<World> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 10).await.unwrap();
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
    let usecase = MatosUseCase::with_test_policies(pool.clone());
    let subject = Subject {
        id: "user-1".into(),
        organization_id,
        actor: None,
        is_admin: true,
    };
    let agent = usecase
        .create_crew_agent(
            subject.clone(),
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
        .unwrap();
    let card = usecase
        .create_card(
            subject,
            CreateCard {
                title: "Relancer".into(),
                description: String::new(),
                provenance: None,
                run_id: None,
                attributes: Default::default(),
            },
        )
        .await
        .unwrap();
    let run_id = RunId::new();
    sqlx::query(
        "INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, created_at) \
         VALUES ($1, $2, $3, 'user-1', 'running', '{agent_task}', now())",
    )
    .bind(run_id.0)
    .bind(id)
    .bind(card.id.0)
    .execute(&pool)
    .await
    .unwrap();
    Some(World {
        pool,
        usecase,
        organization_id,
        agent_id: agent.id,
        card_id: card.id,
        run_id,
    })
}

impl World {
    fn subject(&self, id: &str, is_admin: bool) -> Subject {
        Subject {
            id: id.into(),
            organization_id: self.organization_id,
            actor: None,
            is_admin,
        }
    }

    async fn envelope(&self, max_calls: i32, tools: &[&str]) -> ApprovalEnvelopeId {
        self.usecase
            .create_approval_envelope(
                self.subject("user-1", false),
                NewEnvelope {
                    agent_id: self.agent_id,
                    member: None,
                    tools: tools
                        .iter()
                        .map(|tool| ToolPattern::try_from((*tool).to_owned()).unwrap())
                        .collect(),
                    max_calls,
                    expires_at: Utc::now() + Duration::hours(1),
                },
            )
            .await
            .unwrap()
            .id
    }

    async fn cover(
        &self,
        member: &str,
        tool: &str,
        arguments: &Value,
    ) -> Result<Option<ApprovalEnvelopeId>, CoreError> {
        self.usecase
            .cover_with_envelope(EnvelopedCall {
                organization_id: self.organization_id,
                agent: (self.agent_id, "Darnold"),
                member,
                card_id: self.card_id,
                run_id: self.run_id,
                tool,
                arguments,
            })
            .await
    }

    async fn approvals(&self) -> Vec<(String, Option<String>)> {
        sqlx::query_as(
            "SELECT status, decided_by FROM approvals WHERE organization_id = $1 ORDER BY created_at, id",
        )
        .bind(self.organization_id.0)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn used(&self, id: ApprovalEnvelopeId) -> i32 {
        sqlx::query_scalar("SELECT used_calls FROM approval_envelopes WHERE id = $1")
            .bind(id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn spec_env_1_a_pre_approval_covers_its_calls_and_each_leaves_an_approved_approval() {
    let Some(world) = setup().await else {
        return;
    };
    let id = world.envelope(2, &[TOOL]).await;

    let first = world.cover("user-1", TOOL, &json!({"q": 1})).await.unwrap();
    let second = world.cover("user-1", TOOL, &json!({"q": 2})).await.unwrap();
    let third = world.cover("user-1", TOOL, &json!({"q": 3})).await.unwrap();
    let other_tool = world
        .cover("user-1", "mestier__delete_order", &json!({}))
        .await
        .unwrap();

    assert_eq!(
        (first, second, third, other_tool),
        (Some(id), Some(id), None, None)
    );
    assert_eq!(world.used(id).await, 2);
    let decider = format!("envelope:{id}");
    assert_eq!(
        world.approvals().await,
        vec![
            ("approved".to_owned(), Some(decider.clone())),
            ("approved".to_owned(), Some(decider)),
        ]
    );
    let announced: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE organization_id = $1 AND kind = 'approval.decided'",
    )
    .bind(world.organization_id.0)
    .fetch_one(&world.pool)
    .await
    .unwrap();
    assert_eq!(announced, 2);
}

#[tokio::test]
async fn an_envelope_covers_only_the_member_and_the_agent_it_was_made_for() {
    let Some(world) = setup().await else {
        return;
    };
    world.envelope(5, &["mestier__*"]).await;

    let other_member = world.cover("user-2", TOOL, &json!({})).await.unwrap();
    let covered = world.cover("user-1", TOOL, &json!({})).await.unwrap();
    let other_agent = world
        .usecase
        .cover_with_envelope(EnvelopedCall {
            organization_id: world.organization_id,
            agent: (AgentId::new(), "Autre"),
            member: "user-1",
            card_id: world.card_id,
            run_id: world.run_id,
            tool: TOOL,
            arguments: &json!({"other": true}),
        })
        .await
        .unwrap();

    assert_eq!((other_member, other_agent), (None, None));
    assert!(covered.is_some());
}

#[tokio::test]
async fn spec_env_2_two_concurrent_calls_on_a_one_call_pre_approval_let_one_through() {
    let Some(world) = setup().await else {
        return;
    };
    let id = world.envelope(1, &[TOOL]).await;

    let (left_call, right_call) = (json!({"q": "left"}), json!({"q": "right"}));
    let (left, right) = tokio::join!(
        world.cover("user-1", TOOL, &left_call),
        world.cover("user-1", TOOL, &right_call),
    );

    let passed = [left.unwrap(), right.unwrap()]
        .into_iter()
        .filter(Option::is_some)
        .count();
    assert_eq!(passed, 1);
    assert_eq!(world.used(id).await, 1);
    assert_eq!(world.approvals().await.len(), 1);
}

#[tokio::test]
async fn spec_env_3_an_expired_or_revoked_pre_approval_covers_nothing() {
    let Some(world) = setup().await else {
        return;
    };
    let expired = world.envelope(3, &[TOOL]).await;
    sqlx::query(
        "UPDATE approval_envelopes SET created_at = now() - interval '2 hours', \
         expires_at = now() - interval '1 minute' WHERE id = $1",
    )
    .bind(expired.0)
    .execute(&world.pool)
    .await
    .unwrap();
    let revoked = world.envelope(3, &[TOOL]).await;
    world
        .usecase
        .revoke_approval_envelope(world.subject("user-1", false), revoked)
        .await
        .unwrap();
    world
        .usecase
        .revoke_approval_envelope(world.subject("user-1", false), revoked)
        .await
        .unwrap();

    let covered = world.cover("user-1", TOOL, &json!({})).await.unwrap();

    assert_eq!(covered, None);
    assert!(world.approvals().await.is_empty());
    assert_eq!(world.used(expired).await, 0);
    assert_eq!(world.used(revoked).await, 0);
    let active = world
        .usecase
        .list_approval_envelopes(world.subject("user-1", false), false)
        .await
        .unwrap();
    assert!(active.is_empty());
    let all = world
        .usecase
        .list_approval_envelopes(world.subject("user-1", false), true)
        .await
        .unwrap();
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn spec_env_4_a_member_pre_approves_for_their_own_runs_an_admin_for_anyone() {
    let Some(world) = setup().await else {
        return;
    };
    let draft = |member: Option<&str>| NewEnvelope {
        agent_id: world.agent_id,
        member: member.map(str::to_owned),
        tools: vec![ToolPattern::try_from(TOOL.to_owned()).unwrap()],
        max_calls: 1,
        expires_at: Utc::now() + Duration::hours(1),
    };

    let own = world
        .usecase
        .create_approval_envelope(world.subject("user-1", false), draft(None))
        .await;
    let own_named = world
        .usecase
        .create_approval_envelope(world.subject("user-1", false), draft(Some("user-1")))
        .await;
    let another = world
        .usecase
        .create_approval_envelope(world.subject("user-1", false), draft(Some("user-2")))
        .await;
    let by_an_admin = world
        .usecase
        .create_approval_envelope(world.subject("admin-1", true), draft(Some("user-2")))
        .await
        .unwrap();

    assert!(own.is_ok() && own_named.is_ok());
    assert!(matches!(another, Err(CoreError::Forbidden { .. })));
    assert_eq!(by_an_admin.member, "user-2");
    let refused: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 \
         AND action = 'approval.envelope.manage' AND subject = 'user-1' AND NOT allowed",
    )
    .bind(world.organization_id.0)
    .fetch_one(&world.pool)
    .await
    .unwrap();
    assert_eq!(refused, 1);
    let revoke = world
        .usecase
        .revoke_approval_envelope(world.subject("user-1", false), by_an_admin.id)
        .await;
    assert!(matches!(revoke, Err(CoreError::Forbidden { .. })));
    world
        .usecase
        .revoke_approval_envelope(world.subject("admin-1", true), by_an_admin.id)
        .await
        .unwrap();
    let unknown = world
        .usecase
        .revoke_approval_envelope(world.subject("user-1", false), ApprovalEnvelopeId::new())
        .await;
    assert!(matches!(unknown, Err(CoreError::NotFound)));
}

#[test]
fn spec_env_5_the_limits_refuse_no_call_a_hundred_and_one_calls_and_more_than_a_day() {
    let now = Utc::now();
    assert!(EnvelopeLimits::try_new(1, now + Duration::hours(1), now).is_ok());
    assert!(EnvelopeLimits::try_new(100, now + Duration::hours(24), now).is_ok());
    assert!(EnvelopeLimits::try_new(0, now + Duration::hours(1), now).is_err());
    assert!(EnvelopeLimits::try_new(101, now + Duration::hours(1), now).is_err());
    assert!(
        EnvelopeLimits::try_new(5, now + Duration::hours(24) + Duration::seconds(1), now).is_err()
    );
}

#[tokio::test]
async fn an_unknown_agent_is_not_found_and_a_malformed_draft_is_invalid() {
    let Some(world) = setup().await else {
        return;
    };
    let tools = vec![ToolPattern::try_from(TOOL.to_owned()).unwrap()];
    let unknown = world
        .usecase
        .create_approval_envelope(
            world.subject("user-1", false),
            NewEnvelope {
                agent_id: AgentId::new(),
                member: None,
                tools: tools.clone(),
                max_calls: 1,
                expires_at: Utc::now() + Duration::hours(1),
            },
        )
        .await;
    let too_long = world
        .usecase
        .create_approval_envelope(
            world.subject("user-1", false),
            NewEnvelope {
                agent_id: world.agent_id,
                member: None,
                tools,
                max_calls: 1,
                expires_at: Utc::now() + Duration::hours(25),
            },
        )
        .await;
    assert!(matches!(unknown, Err(CoreError::NotFound)));
    assert!(matches!(too_long, Err(CoreError::Invalid(_))));
}

#[tokio::test]
async fn spec_env_6_an_approval_pending_for_seven_days_and_a_minute_expires_at_the_next_sweep() {
    let Some(world) = setup().await else {
        return;
    };
    let ask = |asked_at| {
        let mut approval = Approval::tool_call(
            world.organization_id,
            (world.agent_id, "Darnold"),
            world.card_id,
            world.run_id,
            TOOL,
            &json!({"asked_at": asked_at}),
            Utc::now() - Duration::days(asked_at) - Duration::minutes(1),
        );
        approval.title = format!("asked {asked_at} days ago");
        approval
    };
    let stale = world.usecase.request_approval(ask(7)).await.unwrap();
    let fresh = world.usecase.request_approval(ask(6)).await.unwrap();

    let expired = world.usecase.sweep_approvals(Utc::now()).await.unwrap();
    let again = world.usecase.sweep_approvals(Utc::now()).await.unwrap();

    assert!(expired >= 1);
    assert_eq!(again, 0);
    let status = |id: matos_common::ApprovalId| {
        let pool = world.pool.clone();
        async move {
            sqlx::query_as::<_, (String, Option<String>)>(
                "SELECT status, decided_by FROM approvals WHERE id = $1",
            )
            .bind(id.0)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(status(stale.id).await, ("expired".to_owned(), None));
    assert_eq!(status(fresh.id).await.0, "pending");
    let announced: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE partition_key = $1 AND kind = 'approval.decided' \
         AND envelope::text LIKE '%expired%'",
    )
    .bind(stale.id.0)
    .fetch_one(&world.pool)
    .await
    .unwrap();
    assert_eq!(announced, 1);
    let decided = world
        .usecase
        .decide_approval(
            &NoHost,
            world.subject("user-1", true),
            stale.id,
            matos_core::domain::approval::Verdict::Approve,
            None,
        )
        .await;
    assert!(matches!(decided, Err(CoreError::Conflict(_))));
}

struct NoHost;

impl CodeHost for NoHost {
    async fn repositories(
        &self,
        _: OrganizationId,
        _: i64,
    ) -> Result<Vec<RepositoryRef>, CoreError> {
        unreachable!()
    }

    async fn repository_listing(
        &self,
        _: OrganizationId,
        _: i64,
    ) -> Result<Vec<RepositoryListing>, CoreError> {
        unreachable!()
    }

    async fn open_issues(
        &self,
        _: OrganizationId,
        _: i64,
        _: &RepositoryRef,
    ) -> Result<Vec<RepositoryIssue>, CoreError> {
        unreachable!()
    }

    async fn branch_head(
        &self,
        _: OrganizationId,
        _: i64,
        _: &RepositoryRef,
        _: &str,
    ) -> Result<Option<String>, CoreError> {
        unreachable!()
    }

    async fn file_at(
        &self,
        _: OrganizationId,
        _: i64,
        _: &RepositoryRef,
        _: &str,
        _: &str,
    ) -> Result<Option<String>, CoreError> {
        unreachable!()
    }

    async fn open_draft_pr(
        &self,
        _: OrganizationId,
        _: i64,
        _: DraftPullRequest,
    ) -> Result<PullRequestUrl, CoreError> {
        unreachable!()
    }
}
