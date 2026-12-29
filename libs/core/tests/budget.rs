#![allow(clippy::unwrap_used)]

use chrono::Utc;
use matos_common::{ConversationId, CoreError, OrganizationId, RunId, StepId, TranscriptId};
use matos_core::{
    MatosUseCase,
    domain::{
        authorization::Subject,
        budget::{BudgetSettings, Limit, PAUSE_REASON_BUDGET, ReservationStatus},
        card::service::CreateCard,
        crew::service::CreateAgent,
        inbox::InboxKind,
        run::{
            Run, RunStatus, StepKind,
            step::{Step, StepStatus},
        },
    },
    infrastructure::postgres,
};
use sqlx::PgPool;
use uuid::Uuid;

const DOLLAR: i64 = 1_000_000;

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
    Some(World {
        usecase: MatosUseCase::with_test_policies(pool.clone()),
        pool,
        organization_id: OrganizationId(id),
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

    async fn run(&self, status: RunStatus) -> Run {
        self.run_by(status, "user-1").await
    }

    async fn run_by(&self, status: RunStatus, initiator: &str) -> Run {
        let transcript = TranscriptId::new();
        let (mut run, _) = Run::queue(
            self.organization_id,
            transcript,
            initiator.into(),
            Run::MEETING_PIPELINE.to_vec(),
            Utc::now(),
        );
        sqlx::query(
            "INSERT INTO transcripts (id, organization_id, submitted_by, title, body, created_at) VALUES ($1, $2, $3, 'Rétro', 'body', now())",
        )
        .bind(transcript.0)
        .bind(self.organization_id.0)
        .bind(initiator)
        .execute(&self.pool)
        .await
        .unwrap();
        if status != RunStatus::Queued {
            run.start(Utc::now()).unwrap();
        }
        sqlx::query(
            "INSERT INTO runs (id, organization_id, transcript_id, initiated_by, status, pipeline, created_at, started_at) VALUES ($1, $2, $3, $4, $5, '{extract,deduplicate,write}', now(), $6)",
        )
        .bind(run.id.0)
        .bind(self.organization_id.0)
        .bind(transcript.0)
        .bind(initiator)
        .bind(run.status.as_str())
        .bind(run.started_at)
        .execute(&self.pool)
        .await
        .unwrap();
        match status {
            RunStatus::Succeeded => {
                sqlx::query(
                    "UPDATE runs SET status = 'succeeded', finished_at = now() WHERE id = $1",
                )
                .bind(run.id.0)
                .execute(&self.pool)
                .await
                .unwrap();
                run.succeed(Utc::now()).unwrap();
            }
            RunStatus::Queued | RunStatus::Running => {}
            other => panic!("not a fixture status: {other:?}"),
        }
        run
    }

    async fn spend(&self, run: RunId, seq: i32, cost_micros: i64) {
        sqlx::query(
            "INSERT INTO run_steps (id, run_id, organization_id, seq, kind, status, attempt, cost_micros, started_at) VALUES ($1, $2, $3, $4, 'extract', 'succeeded', 1, $5, now())",
        )
        .bind(Uuid::now_v7())
        .bind(run.0)
        .bind(self.organization_id.0)
        .bind(seq)
        .bind(cost_micros)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn limit(&self, cents: i64, by: &str) -> Uuid {
        let settings =
            BudgetSettings::new(Some(Limit::new(cents, Some(80)).unwrap()), vec![]).unwrap();
        self.usecase
            .save_budgets(self.subject(by, true), settings)
            .await
            .unwrap();
        self.budget_id().await
    }

    async fn budget_id(&self) -> Uuid {
        sqlx::query_scalar("SELECT id FROM budgets WHERE organization_id = $1 AND agent_id IS NULL")
            .bind(self.organization_id.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn spent(&self) -> i64 {
        self.usecase
            .budgets(self.subject("admin-1", true))
            .await
            .unwrap()
            .spent_micros
    }

    async fn reservations(&self, status: &str) -> i64 {
        sqlx::query_scalar(
            "SELECT count(*) FROM budget_reservations WHERE organization_id = $1 AND status = $2",
        )
        .bind(self.organization_id.0)
        .bind(status)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    async fn conversation(&self) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO conversations (id, organization_id, owner_subject, title, input_tokens, output_tokens, cost_micros, created_at, updated_at) VALUES ($1, $2, 'user-1', 'Captain', 0, 0, 0, now(), now())",
        )
        .bind(id)
        .bind(self.organization_id.0)
        .execute(&self.pool)
        .await
        .unwrap();
        id
    }

    async fn conversation_cost(&self, conversation: Uuid, cost_micros: i64) {
        sqlx::query(
            "INSERT INTO conversation_costs (id, organization_id, conversation_id, owner_subject, model, input_tokens, output_tokens, cost_micros, created_at) VALUES ($1, $2, $3, 'user-1', 'm', 10, 5, $4, now())",
        )
        .bind(Uuid::now_v7())
        .bind(self.organization_id.0)
        .bind(conversation)
        .bind(cost_micros)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn spend_of(&self, agent: Option<Uuid>) -> i64 {
        sqlx::query_scalar("SELECT budget_spend($1, $2, now())")
            .bind(self.organization_id.0)
            .bind(agent)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    async fn alert_levels(&self) -> Vec<i16> {
        sqlx::query_scalar(
            "SELECT a.level FROM budget_alerts a JOIN budgets b ON b.id = a.budget_id WHERE b.organization_id = $1 ORDER BY a.level",
        )
        .bind(self.organization_id.0)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn status(&self, run: RunId) -> (String, Option<String>) {
        sqlx::query_as("SELECT status, paused_reason FROM runs WHERE id = $1")
            .bind(run.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn spec_budget_1_a_reservation_over_the_limit_is_refused_and_recorded() {
    let Some(world) = setup().await else { return };
    let ballast = world.run(RunStatus::Running).await;
    let run = world.run(RunStatus::Running).await;
    world.limit(100, "admin-1").await;
    world.spend(ballast.id, 0, 990_000).await;

    let status = world
        .usecase
        .reserve_for_run(run.id, world.organization_id, 20_000)
        .await
        .unwrap();

    assert_eq!(status, ReservationStatus::Refused);
    assert_eq!(world.reservations("refused").await, 1);
    assert_eq!(world.reservations("reserved").await, 0);
    assert_eq!(world.spent().await, 990_000, "a refusal holds nothing back");
    assert!(world.usecase.run_was_refused(run.id).await.unwrap());
}

#[tokio::test]
async fn spec_budget_1_a_refused_run_is_paused_for_the_budget_and_its_holds_are_released() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    world.limit(100, "admin-1").await;
    world
        .usecase
        .reserve_for_run(run.id, world.organization_id, 400_000)
        .await
        .unwrap();
    let refused = world
        .usecase
        .reserve_for_run(run.id, world.organization_id, 700_000)
        .await
        .unwrap();
    assert_eq!(refused, ReservationStatus::Refused);

    assert!(world.usecase.pause_run_if_refused(run.id).await.unwrap());

    assert_eq!(
        world.status(run.id).await,
        ("paused".into(), Some(PAUSE_REASON_BUDGET.into()))
    );
    assert_eq!(world.reservations("reserved").await, 0);
    assert_eq!(world.reservations("refused").await, 0);
    assert_eq!(world.reservations("released").await, 2);
    assert!(!world.usecase.run_was_refused(run.id).await.unwrap());
    assert!(
        !world.usecase.pause_run_if_refused(run.id).await.unwrap(),
        "nothing refused is left, nothing to pause"
    );
}

#[tokio::test]
async fn spec_budget_2_two_concurrent_reservations_never_exceed_the_limit_together() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    world.limit(100, "admin-1").await;

    let calls = (0..8).map(|_| {
        let usecase = world.usecase.clone();
        let organization_id = world.organization_id;
        let run_id = run.id;
        tokio::spawn(async move {
            usecase
                .reserve_for_run(run_id, organization_id, 600_000)
                .await
                .unwrap()
        })
    });
    let mut reserved = 0;
    for call in calls {
        if call.await.unwrap() == ReservationStatus::Reserved {
            reserved += 1;
        }
    }

    assert_eq!(reserved, 1);
    assert_eq!(world.reservations("reserved").await, 1);
    assert_eq!(world.reservations("refused").await, 7);
    assert_eq!(world.spent().await, 600_000);
}

#[tokio::test]
async fn spec_budget_3_a_recorded_step_releases_its_holds_and_counts_its_real_cost_once() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    world.limit(100, "admin-1").await;
    let held = world
        .usecase
        .reserve_for_step(run.id, world.organization_id, 0, 600_000)
        .await
        .unwrap();
    assert_eq!(held.status, ReservationStatus::Reserved);
    assert_eq!(world.spent().await, 600_000);

    let mut step = Step {
        id: StepId::new(),
        run_id: run.id,
        organization_id: world.organization_id,
        seq: 0,
        kind: StepKind::Extract,
        agent: None,
        status: StepStatus::Running,
        attempt: 1,
        output: None,
        usage: Default::default(),
        cost_micros: 0,
        price_estimated: false,
        latency_ms: None,
        error: None,
        started_at: Utc::now(),
        finished_at: None,
    };
    world
        .usecase
        .record_step(run.clone(), step.clone())
        .await
        .unwrap();
    assert_eq!(
        world.spent().await,
        600_000,
        "a step still running keeps its hold"
    );

    step.status = StepStatus::Succeeded;
    step.cost_micros = 150_000;
    step.finished_at = Some(Utc::now());
    world.usecase.record_step(run, step).await.unwrap();

    assert_eq!(world.spent().await, 150_000);
    assert_eq!(world.reservations("released").await, 1);
    assert_eq!(world.reservations("reserved").await, 0);
}

#[tokio::test]
async fn spec_budget_4_crossing_the_threshold_alerts_each_admin_once() {
    let Some(world) = setup().await else { return };
    let ballast = world.run(RunStatus::Running).await;
    world.limit(100, "admin-2").await;
    let budget_id = world.budget_id().await;
    world
        .usecase
        .grant_budget_override(world.subject("admin-1", true), budget_id, 1, "extra".into())
        .await
        .unwrap();
    world.spend(ballast.id, 0, 850_000).await;

    world.usecase.sweep_budgets(Utc::now()).await.unwrap();
    assert_eq!(world.alert_levels().await, [80]);
    for _ in 0..2 {
        world
            .usecase
            .reserve_for_run(ballast.id, world.organization_id, 1)
            .await
            .unwrap();
        world.usecase.sweep_budgets(Utc::now()).await.unwrap();
    }
    while world.usecase.project_inbox(500, 0).await.unwrap() > 0 {}

    let alerts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE organization_id = $1 AND kind = 'budget.alerted'",
    )
    .bind(world.organization_id.0)
    .fetch_one(&world.pool)
    .await
    .unwrap();
    assert_eq!(alerts, 1);
    for admin in ["admin-1", "admin-2"] {
        let inbox = world
            .usecase
            .list_inbox(world.subject(admin, true), false, None, 50)
            .await
            .unwrap();
        let budget_items: Vec<_> = inbox
            .items
            .iter()
            .filter(|item| item.kind == InboxKind::Budget)
            .collect();
        assert_eq!(budget_items.len(), 1, "{admin}");
        assert_eq!(budget_items[0].link.as_deref(), Some("/audit/budgets"));
    }
    let outsider = world
        .usecase
        .list_inbox(world.subject("member-1", false), false, None, 50)
        .await
        .unwrap();
    assert!(
        outsider
            .items
            .iter()
            .all(|item| item.kind != InboxKind::Budget)
    );
}

#[tokio::test]
async fn spec_budget_4_reaching_the_limit_raises_a_second_alert() {
    let Some(world) = setup().await else { return };
    let ballast = world.run(RunStatus::Running).await;
    world.limit(100, "admin-1").await;
    world.spend(ballast.id, 0, 850_000).await;
    world.usecase.sweep_budgets(Utc::now()).await.unwrap();
    assert_eq!(world.alert_levels().await, [80]);
    world.spend(ballast.id, 1, 200_000).await;
    world.usecase.sweep_budgets(Utc::now()).await.unwrap();
    world.usecase.sweep_budgets(Utc::now()).await.unwrap();
    assert_eq!(world.alert_levels().await, [80, 100]);
}

#[tokio::test]
async fn spec_budget_5_an_override_resumes_the_paused_runs_it_covers() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    let other = world.run(RunStatus::Running).await;
    let budget_id = world.limit(100, "admin-1").await;
    world
        .usecase
        .reserve_for_run(run.id, world.organization_id, 2 * DOLLAR)
        .await
        .unwrap();
    assert!(world.usecase.pause_run_if_refused(run.id).await.unwrap());
    assert_eq!(world.status(other.id).await.0, "running");

    let granted = world
        .usecase
        .grant_budget_override(
            world.subject("admin-1", true),
            budget_id,
            100,
            "launch week".into(),
        )
        .await
        .unwrap();

    assert_eq!(granted.resumed, [run.id]);
    assert_eq!(world.status(run.id).await, ("queued".into(), None));
    assert_eq!(world.status(other.id).await.0, "running");
    let resumed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM outbox_events WHERE kind = 'run.resumed' AND organization_id = $1",
    )
    .bind(world.organization_id.0)
    .fetch_one(&world.pool)
    .await
    .unwrap();
    assert_eq!(resumed, 1);
    let overview = world
        .usecase
        .budgets(world.subject("admin-1", true))
        .await
        .unwrap();
    assert_eq!(overview.overrides.len(), 1);
    assert_eq!(overview.overrides[0].reason, "launch week");
    assert_eq!(overview.items[0].budget.override_cents, 100);
    let accepted = world
        .usecase
        .reserve_for_run(run.id, world.organization_id, DOLLAR + 500_000)
        .await
        .unwrap();
    assert_eq!(accepted, ReservationStatus::Reserved);
}

#[tokio::test]
async fn an_override_survives_saving_the_budgets_again() {
    let Some(world) = setup().await else { return };
    let budget_id = world.limit(100, "admin-1").await;
    world
        .usecase
        .grant_budget_override(world.subject("admin-1", true), budget_id, 50, "peak".into())
        .await
        .unwrap();

    let again = world.limit(200, "admin-1").await;

    assert_eq!(again, budget_id);
    let overview = world
        .usecase
        .budgets(world.subject("admin-1", true))
        .await
        .unwrap();
    assert_eq!(overview.overrides.len(), 1);
    assert_eq!(overview.items[0].budget.override_cents, 50);
}

#[tokio::test]
async fn an_override_needs_a_budget_an_amount_and_a_reason() {
    let Some(world) = setup().await else { return };
    let admin = world.subject("admin-1", true);
    let missing = world
        .usecase
        .grant_budget_override(admin.clone(), Uuid::now_v7(), 10, "why".into())
        .await
        .unwrap_err();
    assert!(matches!(missing, CoreError::NotFound));
    let budget_id = world.limit(100, "admin-1").await;
    for (cents, reason) in [(0, "why"), (10, "   ")] {
        let refused = world
            .usecase
            .grant_budget_override(admin.clone(), budget_id, cents, reason.into())
            .await
            .unwrap_err();
        assert!(matches!(refused, CoreError::Invalid(_)), "{cents} {reason}");
    }
}

#[tokio::test]
async fn spec_budget_6_a_member_who_asks_for_an_override_is_refused_and_audited() {
    let Some(world) = setup().await else { return };
    let budget_id = world.limit(100, "admin-1").await;

    let refused = world
        .usecase
        .grant_budget_override(
            world.subject("member-1", false),
            budget_id,
            100,
            "please".into(),
        )
        .await
        .unwrap_err();

    assert!(matches!(refused, CoreError::Forbidden { .. }));
    let overrides: i64 =
        sqlx::query_scalar("SELECT count(*) FROM budget_overrides WHERE budget_id = $1")
            .bind(budget_id)
            .fetch_one(&world.pool)
            .await
            .unwrap();
    assert_eq!(overrides, 0);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM authorization_decisions WHERE organization_id = $1 AND action = 'budget.manage' AND subject = 'member-1' AND NOT allowed",
    )
    .bind(world.organization_id.0)
    .fetch_one(&world.pool)
    .await
    .unwrap();
    assert_eq!(audited, 1);
}

#[tokio::test]
async fn spec_budget_10_without_a_budget_a_reservation_is_always_reserved() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;

    for estimate in [0, DOLLAR, i64::MAX / 4] {
        let status = world
            .usecase
            .reserve_for_run(run.id, world.organization_id, estimate)
            .await
            .unwrap();
        assert_eq!(status, ReservationStatus::Reserved, "{estimate}");
    }
    assert_eq!(world.reservations("reserved").await, 3);
}

#[tokio::test]
async fn an_agent_budget_refuses_that_agents_runs_only() {
    let Some(world) = setup().await else { return };
    let admin = world.subject("admin-1", true);
    let agent = world
        .usecase
        .create_crew_agent(
            admin.clone(),
            CreateAgent {
                slug: "iris".into(),
                name: "Iris".into(),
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
        .unwrap();
    let card = world
        .usecase
        .create_card_linked(
            world.subject("user-1", false),
            CreateCard {
                title: "Relancer".into(),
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
    let task_run = RunId::new();
    sqlx::query("INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, created_at) VALUES ($1, $2, $3, 'user-1', 'running', '{agent_task}', now())")
        .bind(task_run.0)
        .bind(world.organization_id.0)
        .bind(card.id.0)
        .execute(&world.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO agent_tasks (run_id, organization_id, card_id, agent_id, allow_writes, created_by, created_at) VALUES ($1, $2, $3, $4, false, 'user-1', now())")
        .bind(task_run.0)
        .bind(world.organization_id.0)
        .bind(card.id.0)
        .bind(agent.id.0)
        .execute(&world.pool)
        .await
        .unwrap();
    let meeting = world.run(RunStatus::Running).await;
    let settings =
        BudgetSettings::new(None, vec![(agent.id, Limit::new(100, None).unwrap())]).unwrap();
    world.usecase.save_budgets(admin, settings).await.unwrap();

    let over = world
        .usecase
        .reserve_for_run(task_run, world.organization_id, 2 * DOLLAR)
        .await
        .unwrap();
    let elsewhere = world
        .usecase
        .reserve_for_run(meeting.id, world.organization_id, 2 * DOLLAR)
        .await
        .unwrap();

    assert_eq!(over, ReservationStatus::Refused);
    assert_eq!(elsewhere, ReservationStatus::Reserved);
}

#[tokio::test]
async fn the_sweep_releases_old_holds_of_finished_runs_and_keeps_the_others() {
    let Some(world) = setup().await else { return };
    let finished = world.run(RunStatus::Succeeded).await;
    let running = world.run(RunStatus::Running).await;
    for run in [&finished, &running] {
        world
            .usecase
            .reserve_for_step(run.id, world.organization_id, 0, 1_000)
            .await
            .unwrap();
    }
    world
        .usecase
        .reserve_for_step(finished.id, world.organization_id, 1, 1_000)
        .await
        .unwrap();
    let mut tx = world.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE budget_reservations SET created_at = now() - interval '3 hours' WHERE run_id = ANY($1) AND seq = 0",
    )
    .bind([finished.id.0, running.id.0])
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    world.usecase.sweep_budgets(Utc::now()).await.unwrap();

    assert_eq!(world.reservations("released").await, 1);
    assert_eq!(world.reservations("reserved").await, 2);
}

#[tokio::test]
async fn a_call_that_failed_gives_its_hold_back() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    let held = world
        .usecase
        .reserve_for_step(run.id, world.organization_id, 0, 5_000)
        .await
        .unwrap();
    world.usecase.release_reservation(held.id).await.unwrap();
    assert_eq!(world.reservations("released").await, 1);
    assert_eq!(
        world
            .usecase
            .release_run_reservations(run.id)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn a_cancelled_run_is_not_paused_and_a_paused_run_can_be_cancelled() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    world.limit(100, "admin-1").await;
    assert!(world.usecase.pause_run_for_budget(run.id).await.unwrap());
    assert!(!world.usecase.pause_run_for_budget(run.id).await.unwrap());
    let cancelled = world
        .usecase
        .cancel_run(world.subject("user-1", false), run.id)
        .await
        .unwrap();
    assert_eq!(cancelled, matos_core::RunCancellation::Cancelled);
    assert_eq!(world.status(run.id).await.0, "cancelled");
    assert!(!world.usecase.pause_run_for_budget(run.id).await.unwrap());
}

#[tokio::test]
async fn a_refused_reservation_can_never_be_turned_back_into_a_hold() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    world.limit(1, "admin-1").await;
    let status = world
        .usecase
        .reserve_for_run(run.id, world.organization_id, 20_000)
        .await
        .unwrap();
    assert_eq!(status, ReservationStatus::Refused);

    let reopened =
        sqlx::query("UPDATE budget_reservations SET status = 'reserved' WHERE run_id = $1")
            .bind(run.id.0)
            .execute(&world.pool)
            .await;

    assert!(reopened.is_err(), "only reserved to released is allowed");
    assert_eq!(world.reservations("refused").await, 1);
}

#[tokio::test]
async fn the_organization_budget_query_ignores_agent_budgets_and_counts_overrides() {
    let Some(world) = setup().await else { return };
    let admin = world.subject("admin-1", true);
    let agent = world
        .usecase
        .create_crew_agent(
            admin.clone(),
            CreateAgent {
                slug: "iris".into(),
                name: "Iris".into(),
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
        .unwrap();
    let card = world
        .usecase
        .create_card_linked(
            world.subject("user-1", false),
            CreateCard {
                title: "Relancer".into(),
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
    let task_run = RunId::new();
    sqlx::query("INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, created_at) VALUES ($1, $2, $3, 'user-1', 'running', '{agent_task}', now())")
        .bind(task_run.0)
        .bind(world.organization_id.0)
        .bind(card.id.0)
        .execute(&world.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO agent_tasks (run_id, organization_id, card_id, agent_id, allow_writes, created_by, created_at) VALUES ($1, $2, $3, $4, false, 'user-1', now())")
        .bind(task_run.0)
        .bind(world.organization_id.0)
        .bind(card.id.0)
        .bind(agent.id.0)
        .execute(&world.pool)
        .await
        .unwrap();
    world.spend(task_run, 1, 2 * DOLLAR).await;
    let settings = BudgetSettings::new(
        Some(Limit::new(1_000_000, None).unwrap()),
        vec![(agent.id, Limit::new(100, None).unwrap())],
    )
    .unwrap();
    world
        .usecase
        .save_budgets(admin.clone(), settings)
        .await
        .unwrap();

    let agents_only = world
        .usecase
        .spent_organization_budget(world.organization_id)
        .await
        .unwrap();
    assert!(agents_only.is_none());

    let settings = BudgetSettings::new(
        Some(Limit::new(100, None).unwrap()),
        vec![(agent.id, Limit::new(100, None).unwrap())],
    )
    .unwrap();
    world
        .usecase
        .save_budgets(admin.clone(), settings)
        .await
        .unwrap();
    let spent = world
        .usecase
        .spent_organization_budget(world.organization_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(spent.budget.agent_id, None);

    let budget_id = world.budget_id().await;
    world
        .usecase
        .grant_budget_override(admin, budget_id, 200, "month end".into())
        .await
        .unwrap();
    let covered = world
        .usecase
        .spent_organization_budget(world.organization_id)
        .await
        .unwrap();
    assert!(covered.is_none());
}

#[tokio::test]
async fn without_a_budget_the_organization_budget_query_finds_nothing() {
    let Some(world) = setup().await else { return };
    let none = world
        .usecase
        .spent_organization_budget(world.organization_id)
        .await
        .unwrap();
    assert!(none.is_none());
}

#[tokio::test]
async fn captain_costs_count_for_the_organization_budget_and_not_for_an_agent_budget() {
    let Some(world) = setup().await else { return };
    let conversation = world.conversation().await;
    world.conversation_cost(conversation, 7_000).await;

    assert_eq!(world.spend_of(None).await, 7_000);
    assert_eq!(world.spend_of(Some(Uuid::now_v7())).await, 0);
}

#[tokio::test]
async fn a_conversation_reservation_that_does_not_fit_is_refused_and_one_that_fits_is_held() {
    let Some(world) = setup().await else { return };
    world.limit(100, "admin-1").await;
    let conversation = world.conversation().await;

    let fits = world
        .usecase
        .reserve_for_conversation(
            world.organization_id,
            ConversationId(conversation),
            DOLLAR / 2,
        )
        .await
        .unwrap();
    let over = world
        .usecase
        .reserve_for_conversation(world.organization_id, ConversationId(conversation), DOLLAR)
        .await
        .unwrap();

    assert_eq!(fits.status, ReservationStatus::Reserved);
    assert_eq!(over.status, ReservationStatus::Refused);
}

#[tokio::test]
async fn the_sweep_releases_an_old_conversation_hold_and_keeps_a_recent_one() {
    let Some(world) = setup().await else { return };
    let conversation = world.conversation().await;
    let old = world
        .usecase
        .reserve_for_conversation(world.organization_id, ConversationId(conversation), 1_000)
        .await
        .unwrap();
    world
        .usecase
        .reserve_for_conversation(world.organization_id, ConversationId(conversation), 1_000)
        .await
        .unwrap();
    let mut tx = world.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE budget_reservations SET created_at = now() - interval '3 hours' WHERE id = $1",
    )
    .bind(old.id)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    world.usecase.sweep_budgets(Utc::now()).await.unwrap();

    assert_eq!(world.reservations("released").await, 1);
    assert_eq!(world.reservations("reserved").await, 1);
}

impl World {
    async fn member(&self, subject: &str) {
        sqlx::query("INSERT INTO members (organization_id, subject, name, last_seen_at) VALUES ($1, $2, $2, now())")
            .bind(self.organization_id.0)
            .bind(subject)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    async fn member_limit(&self, subject: &str, cents: i64) {
        let settings = BudgetSettings::new(None, vec![])
            .unwrap()
            .with_members(vec![(subject.into(), Limit::new(cents, Some(80)).unwrap())])
            .unwrap();
        self.usecase
            .save_budgets(self.subject("admin-1", true), settings)
            .await
            .unwrap();
    }

    async fn reservation_of(&self, run: RunId) -> Uuid {
        sqlx::query_scalar("SELECT id FROM budget_reservations WHERE run_id = $1")
            .bind(run.0)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn spec_117_a_member_budget_refuses_that_members_run_and_not_another_members() {
    let Some(world) = setup().await else { return };
    world.member("alice").await;
    world.member("bob").await;
    let ballast = world.run_by(RunStatus::Running, "alice").await;
    let alice = world.run_by(RunStatus::Running, "alice").await;
    let bob = world.run_by(RunStatus::Running, "bob").await;
    world.member_limit("alice", 100).await;
    world.spend(ballast.id, 0, 990_000).await;

    let refused = world
        .usecase
        .reserve_for_run(alice.id, world.organization_id, 20_000)
        .await
        .unwrap();
    let allowed = world
        .usecase
        .reserve_for_run(bob.id, world.organization_id, 20_000)
        .await
        .unwrap();

    assert_eq!(refused, ReservationStatus::Refused);
    assert_eq!(allowed, ReservationStatus::Reserved);
    let overview = world
        .usecase
        .budgets(world.subject("admin-1", true))
        .await
        .unwrap();
    let item = &overview.items[0];
    assert_eq!(item.budget.member_subject.as_deref(), Some("alice"));
    assert_eq!(item.spent_micros, 990_000);
}

#[tokio::test]
async fn spec_117_a_member_budget_counts_the_members_conversations_and_reservations() {
    let Some(world) = setup().await else { return };
    world.member("user-1").await;
    world.member_limit("user-1", 100).await;
    let conversation = world.conversation().await;
    world.conversation_cost(conversation, 900_000).await;

    let refused = world
        .usecase
        .reserve_for_conversation(world.organization_id, ConversationId(conversation), 200_000)
        .await
        .unwrap();

    assert_eq!(refused.status, ReservationStatus::Refused);
    let spend: i64 = sqlx::query_scalar("SELECT budget_spend($1, NULL, now(), 'user-1')")
        .bind(world.organization_id.0)
        .fetch_one(&world.pool)
        .await
        .unwrap();
    assert_eq!(spend, 900_000);
    let other: i64 = sqlx::query_scalar("SELECT budget_spend($1, NULL, now(), 'someone-else')")
        .bind(world.organization_id.0)
        .fetch_one(&world.pool)
        .await
        .unwrap();
    assert_eq!(other, 0);
}

#[tokio::test]
async fn spec_117_a_member_budget_names_only_members_of_the_organization() {
    let Some(world) = setup().await else { return };
    world.member("alice").await;
    let settings = BudgetSettings::new(None, vec![])
        .unwrap()
        .with_members(vec![("stranger".into(), Limit::new(100, None).unwrap())])
        .unwrap();

    let error = world
        .usecase
        .save_budgets(world.subject("admin-1", true), settings)
        .await
        .unwrap_err();

    assert!(matches!(error, CoreError::Invalid(_)));
}

#[tokio::test]
async fn spec_117_a_member_budget_does_not_stop_an_agent_run_of_another_member() {
    let Some(world) = setup().await else { return };
    world.member("alice").await;
    world.member_limit("alice", 100).await;
    let bob = world.run_by(RunStatus::Running, "bob").await;
    world.spend(bob.id, 0, 5 * DOLLAR).await;

    assert!(
        world
            .usecase
            .spent_organization_budget(world.organization_id)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn spec_117_a_settled_reservation_counts_what_the_call_cost_and_only_once() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    world.limit(100, "admin-1").await;
    world
        .usecase
        .reserve_for_run(run.id, world.organization_id, 600_000)
        .await
        .unwrap();
    let id = world.reservation_of(run.id).await;
    assert_eq!(world.spent().await, 600_000);

    assert!(world.usecase.settle_reservation(id, 150_000).await.unwrap());
    assert_eq!(world.spent().await, 150_000);
    assert!(!world.usecase.settle_reservation(id, 10).await.unwrap());
    assert_eq!(world.spent().await, 150_000);
    assert_eq!(world.reservations("reserved").await, 1);

    let fits = world
        .usecase
        .reserve_for_run(run.id, world.organization_id, 800_000)
        .await
        .unwrap();
    assert_eq!(fits, ReservationStatus::Reserved);
}

#[tokio::test]
async fn spec_117_a_call_dearer_than_its_estimate_counts_what_it_cost_and_frees_nothing() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    world
        .usecase
        .reserve_for_run(run.id, world.organization_id, 100_000)
        .await
        .unwrap();
    let id = world.reservation_of(run.id).await;

    assert!(world.usecase.settle_reservation(id, 300_000).await.unwrap());

    assert_eq!(world.spent().await, 300_000);
}

#[tokio::test]
async fn spec_117_a_settled_reservation_is_released_by_the_run_and_cannot_be_settled_again() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    world
        .usecase
        .reserve_for_run(run.id, world.organization_id, 100_000)
        .await
        .unwrap();
    let id = world.reservation_of(run.id).await;
    world.usecase.settle_reservation(id, 40_000).await.unwrap();

    assert_eq!(
        world
            .usecase
            .release_run_reservations(run.id)
            .await
            .unwrap(),
        1
    );

    assert_eq!(world.spent().await, 0);
    assert!(!world.usecase.settle_reservation(id, 40_000).await.unwrap());
    let settled: Option<i64> =
        sqlx::query_scalar("SELECT actual_micros FROM budget_reservations WHERE id = $1")
            .bind(id)
            .fetch_one(&world.pool)
            .await
            .unwrap();
    assert_eq!(settled, Some(40_000));
}

#[tokio::test]
async fn spec_117_only_the_amount_of_a_reservation_can_be_settled() {
    let Some(world) = setup().await else { return };
    let run = world.run(RunStatus::Running).await;
    world
        .usecase
        .reserve_for_run(run.id, world.organization_id, 100_000)
        .await
        .unwrap();
    let id = world.reservation_of(run.id).await;

    for statement in [
        "UPDATE budget_reservations SET estimate_micros = 1 WHERE id = $1",
        "UPDATE budget_reservations SET actual_micros = -1 WHERE id = $1",
        "UPDATE budget_reservations SET member_subject = 'x' WHERE id = $1",
    ] {
        assert!(
            sqlx::query(statement)
                .bind(id)
                .execute(&world.pool)
                .await
                .is_err(),
            "{statement}"
        );
    }
}
