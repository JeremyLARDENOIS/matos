#![allow(clippy::unwrap_used)]

//! The runner path against a real database: runners, sessions, the turns
//! they queue, and what the runners' reports do to them. `runners` is
//! global, so each test first sends the runners of earlier tests offline.

use chrono::{Duration, Utc};
use matos_common::{AgentId, CardId, OrganizationId, RunId};
use matos_core::{
    IntegrateSession, LoopStep, MatosUseCase,
    domain::{
        agent_task::{AgentRunError, AgentRunRefusal, RepositoryTarget, StartAgentRun},
        authorization::Subject,
        card::{Column, edit::EditCard, service::CreateCard, service::MoveCard},
        client::links::Change,
        crew::service::CreateAgent,
        run::{RunStatus, event::RunEventKind, stream::RunStreamNotice},
        runner::RunnerSettings,
        session::{
            IntegrationMode, SessionStatus,
            review::{ReviewSettings, ReviewState},
        },
    },
    infrastructure::postgres,
};
use matos_runner_protocol::{
    CommitRef, Harness, HarnessInfo, Outcome, PushReport, RunnerAnnounced, RunnerId,
    SessionIntegrated, SessionStarted, TurnAccepted, TurnEvent, TurnEventKind, TurnFinished,
    TurnRole,
};
use sqlx::PgPool;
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

fn member(organization_id: OrganizationId) -> Subject {
    Subject {
        id: "user-1".into(),
        organization_id,
        actor: None,
        is_admin: false,
    }
}

fn settings() -> RunnerSettings {
    RunnerSettings {
        git_url_template: "git@forge.test:{repository}.git".into(),
        default_base_branch: "main".into(),
        deadline_secs: 600,
        push: true,
        integration_mode: IntegrationMode::PullRequest,
        target_branch: None,
        review: ReviewSettings::default(),
    }
}

struct World {
    pool: PgPool,
    usecase: MatosUseCase,
    organization_id: OrganizationId,
    agent_id: AgentId,
    card_id: CardId,
}

async fn world() -> Option<World> {
    let url = database_url().or_else(|| {
        eprintln!("skipped: DATABASE_URL is unset");
        None
    })?;
    let pool = postgres::connect(&url, 4).await.unwrap();
    sqlx::query("UPDATE runners SET last_seen_at = now() - interval '1 day'")
        .execute(&pool)
        .await
        .unwrap();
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
    let agent = usecase
        .create_crew_agent(
            Subject {
                is_admin: true,
                ..member(organization_id)
            },
            CreateAgent {
                slug: "dev".into(),
                name: "Dev".into(),
                role: String::new(),
                description: String::new(),
                model: "claude-opus-5".into(),
                hue: 0,
                reports_to: None,
                instructions: "Tu codes proprement.".into(),
                connector_grants: vec![],
                repository_grants: vec!["acme/web".into()],
            },
        )
        .await
        .unwrap();
    let card = usecase
        .create_card(
            member(organization_id),
            CreateCard {
                title: "Implémente le parser".into(),
                description: "Lis l'en-tête".into(),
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
        .edit_card(member(organization_id), card.id, edit)
        .await
        .unwrap();
    usecase
        .move_card(
            member(organization_id),
            card.id,
            MoveCard {
                to: Column::Todo,
                expected_version: card.version,
                run_id: None,
            },
        )
        .await
        .unwrap();
    Some(World {
        pool,
        usecase,
        organization_id,
        agent_id: agent.id,
        card_id: card.id,
    })
}

fn runner_name() -> String {
    format!("r{}", &Uuid::now_v7().simple().to_string()[20..])
}

async fn announce(world: &World, name: &str) -> RunnerId {
    let runner_id = RunnerId::try_from(name.to_owned()).unwrap();
    world
        .usecase
        .record_runner_announcement(
            RunnerAnnounced {
                runner_id: runner_id.clone(),
                name: format!("machine {name}"),
                harnesses: vec![HarnessInfo {
                    harness: Harness::Claude,
                    version: Some("2.1.0".into()),
                    signed_in: Some(true),
                }],
                labels: vec!["local".into()],
                heartbeat_secs: 30,
            },
            Utc::now(),
        )
        .await
        .unwrap();
    runner_id
}

async fn pin_agent(world: &World, runner: &RunnerId) {
    sqlx::query(
        "UPDATE agents SET config = jsonb_build_object('runner_id', $2::text) WHERE id = $1",
    )
    .bind(world.agent_id.0)
    .bind(runner.as_str())
    .execute(&world.pool)
    .await
    .unwrap();
}

async fn version(world: &World) -> i32 {
    sqlx::query_scalar("SELECT version FROM cards WHERE id = $1")
        .bind(world.card_id.0)
        .fetch_one(&world.pool)
        .await
        .unwrap()
}

async fn start(world: &World) -> Result<matos_core::QueuedTurn, AgentRunError> {
    world
        .usecase
        .start_runner_turn(
            member(world.organization_id),
            world.card_id,
            StartAgentRun {
                expected_version: version(world).await,
                allow_writes: false,
                model: None,
            },
            RepositoryTarget::new("acme/web".parse().unwrap(), None).unwrap(),
            &settings(),
        )
        .await
}

async fn status(world: &World, run_id: RunId) -> RunStatus {
    world
        .usecase
        .get_run(member(world.organization_id), run_id)
        .await
        .unwrap()
        .run
        .status
}

fn finished(turn: &matos_core::QueuedTurn, outcome: Outcome) -> TurnFinished {
    TurnFinished {
        run_id: turn.turn.run_id,
        session_id: turn.turn.session_id,
        outcome,
        summary: Some("Le parser est en place.".into()),
        head: Some("abcdef0123".into()),
        commits: vec![CommitRef {
            sha: "abcdef0123".into(),
            subject: "feat(parser): parse the header".into(),
        }],
        push: None,
    }
}

#[tokio::test]
async fn an_announcement_is_kept_and_refreshed() {
    let Some(world) = world().await else {
        return;
    };
    let name = runner_name();
    announce(&world, &name).await;
    announce(&world, &name).await;

    let runners = world
        .usecase
        .list_runners(member(world.organization_id))
        .await
        .unwrap();
    let runner = runners
        .iter()
        .find(|runner| runner.id.as_str() == name)
        .unwrap();

    assert_eq!(runner.name, format!("machine {name}"));
    assert_eq!(runner.harnesses[0].harness, Harness::Claude);
    assert_eq!(runner.labels, ["local"]);
    assert!(runner.is_online(Utc::now()));
    assert!(!runner.is_online(Utc::now() + Duration::seconds(91)));
}

#[tokio::test]
async fn the_first_turn_opens_a_session_on_the_only_online_runner() {
    let Some(world) = world().await else {
        return;
    };
    let runner = announce(&world, &runner_name()).await;

    let queued = start(&world).await.unwrap();

    let turn = &queued.turn;
    assert_eq!(turn.runner_id, runner);
    assert_eq!(turn.harness, Harness::Claude);
    assert_eq!(turn.workspace.repository, "git@forge.test:acme/web.git");
    assert_eq!(turn.workspace.base_branch, "main");
    assert!(turn.workspace.branch.starts_with("matos/"));
    assert_eq!(turn.cli_session_id, None);
    assert!(turn.prompt.contains("Title: Implémente le parser"));
    assert_eq!(turn.instructions.as_deref(), Some("Tu codes proprement."));
    assert_eq!(turn.limits.deadline_secs, 600);
    let session = world
        .usecase
        .session_of_run(queued.run_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(session.id.0, turn.session_id);
    assert_eq!(session.status, SessionStatus::Active);
    assert_eq!(status(&world, queued.run_id).await, RunStatus::Queued);
}

#[tokio::test]
async fn the_agents_runner_wins_and_two_online_runners_without_one_are_refused() {
    let Some(world) = world().await else {
        return;
    };
    announce(&world, &runner_name()).await;
    let pinned = announce(&world, &runner_name()).await;

    let refused = start(&world).await.unwrap_err();
    assert!(
        matches!(&refused, AgentRunError::Refused(AgentRunRefusal::NoRunner(message)) if message.contains("plusieurs runners")),
        "{refused:?}"
    );
    assert_eq!(AgentRunRefusal::NoRunner(String::new()).code(), "no_runner");

    pin_agent(&world, &pinned).await;
    let queued = start(&world).await.unwrap();
    assert_eq!(queued.turn.runner_id, pinned);
}

#[tokio::test]
async fn no_runner_online_refuses_the_turn_and_queues_nothing() {
    let Some(world) = world().await else {
        return;
    };

    let refused = start(&world).await.unwrap_err();

    assert!(matches!(
        refused,
        AgentRunError::Refused(AgentRunRefusal::NoRunner(_))
    ));
    let runs: i64 = sqlx::query_scalar("SELECT count(*) FROM runs WHERE card_id = $1")
        .bind(world.card_id.0)
        .fetch_one(&world.pool)
        .await
        .unwrap();
    assert_eq!(runs, 0);
}

#[tokio::test]
async fn the_runners_reports_run_the_turn_and_the_next_one_resumes_the_session() {
    let Some(world) = world().await else {
        return;
    };
    announce(&world, &runner_name()).await;
    let first = start(&world).await.unwrap();
    let (run_id, session_id) = (first.turn.run_id, first.turn.session_id);
    assert!(first.turn.push, "the settings ask the runner to push");
    assert!(matches!(
        start(&world).await,
        Err(AgentRunError::Core(matos_common::CoreError::Conflict(_)))
    ));

    let accepted = TurnAccepted {
        run_id,
        session_id,
        runner_id: first.turn.runner_id.clone(),
    };
    assert!(world.usecase.accept_runner_turn(&accepted).await.unwrap());
    assert!(!world.usecase.accept_runner_turn(&accepted).await.unwrap());
    assert_eq!(status(&world, first.run_id).await, RunStatus::Running);

    assert!(
        world
            .usecase
            .record_cli_session(&SessionStarted {
                run_id,
                session_id,
                harness: Harness::Claude,
                cli_session_id: "cli-42".into(),
            })
            .await
            .unwrap()
    );

    let text = TurnEvent {
        run_id,
        session_id,
        seq: 2,
        event: TurnEventKind::Text {
            text: "Je lis le code.".into(),
        },
    };
    let notice = world.usecase.record_runner_turn_event(&text).await.unwrap();
    assert_eq!(
        notice,
        Some(RunStreamNotice::Events {
            run: run_id,
            org: world.organization_id.0,
            last: 2
        })
    );
    world.usecase.record_runner_turn_event(&text).await.unwrap();
    let delta = TurnEvent {
        seq: 1,
        event: TurnEventKind::Delta { text: "Je".into() },
        ..text.clone()
    };
    assert_eq!(
        world
            .usecase
            .record_runner_turn_event(&delta)
            .await
            .unwrap(),
        None
    );
    let position = world
        .usecase
        .runner_turn_position(first.run_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(position.last_seq, 2);
    let events = world
        .usecase
        .list_run_events(member(world.organization_id), first.run_id, 0, 100)
        .await
        .unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, RunEventKind::AssistantText);
    assert_eq!(events[0].payload["text"], "Je lis le code.");

    let mut first_finished = finished(&first, Outcome::Completed);
    first_finished.push = Some(PushReport {
        branch: first.turn.workspace.branch.clone(),
        pushed: false,
        reason: Some("bloqué par le garde-fou : chemin sensible : deploy/x".into()),
    });
    let done = world
        .usecase
        .finish_runner_turn(&first_finished, &settings())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.run.status, RunStatus::Succeeded);
    assert_eq!(done.actor.as_deref(), Some("agent:dev"));
    let body = done.comment.clone().unwrap();
    assert!(body.starts_with("Le parser est en place."));
    assert!(body.contains("`abcdef0` feat(parser): parse the header"));
    assert!(body.ends_with("non poussée : bloqué par le garde-fou : chemin sensible : deploy/x"));
    assert_eq!(
        done.notice,
        Some(RunStreamNotice::Events {
            run: run_id,
            org: world.organization_id.0,
            last: 3
        })
    );
    let events = world
        .usecase
        .list_run_events(member(world.organization_id), first.run_id, 0, 100)
        .await
        .unwrap();
    assert_eq!(events.last().unwrap().kind, RunEventKind::System);
    assert!(
        events.last().unwrap().payload["text"]
            .as_str()
            .unwrap()
            .contains("non poussée")
    );
    world.usecase.comment_finished_turn(&done).await.unwrap();
    assert_eq!(
        world
            .usecase
            .finish_runner_turn(&finished(&first, Outcome::Completed), &settings())
            .await
            .unwrap(),
        None
    );
    assert_eq!(status(&world, first.run_id).await, RunStatus::Succeeded);

    world
        .usecase
        .comment_card(
            member(world.organization_id),
            world.card_id,
            "Ajoute des tests".into(),
            None,
        )
        .await
        .unwrap();
    let second = start(&world).await.unwrap();
    assert_eq!(second.turn.session_id, session_id);
    assert_eq!(second.turn.workspace.branch, first.turn.workspace.branch);
    assert_eq!(second.turn.cli_session_id.as_deref(), Some("cli-42"));
    assert_eq!(second.turn.prompt, "Ajoute des tests");
}

#[tokio::test]
async fn starting_over_closes_the_session_and_the_next_turn_opens_a_new_one() {
    let Some(world) = world().await else {
        return;
    };
    announce(&world, &runner_name()).await;
    let first = start(&world).await.unwrap();
    let session_id = matos_common::SessionId(first.turn.session_id);
    let member = member(world.organization_id);

    let busy = world
        .usecase
        .close_card_session(member.clone(), world.card_id, session_id)
        .await
        .unwrap_err();
    assert!(
        matches!(busy, matos_common::CoreError::Conflict(_)),
        "{busy:?}"
    );

    world
        .usecase
        .accept_runner_turn(&TurnAccepted {
            run_id: first.turn.run_id,
            session_id: first.turn.session_id,
            runner_id: first.turn.runner_id.clone(),
        })
        .await
        .unwrap();
    world
        .usecase
        .finish_runner_turn(&finished(&first, Outcome::Completed), &settings())
        .await
        .unwrap();
    let elsewhere = world
        .usecase
        .close_card_session(member.clone(), CardId::new(), session_id)
        .await
        .unwrap_err();
    assert!(matches!(elsewhere, matos_common::CoreError::NotFound));

    let closed = world
        .usecase
        .close_card_session(member.clone(), world.card_id, session_id)
        .await
        .unwrap();
    assert_eq!(closed.status, SessionStatus::Closed);
    let again = world
        .usecase
        .close_card_session(member.clone(), world.card_id, session_id)
        .await
        .unwrap_err();
    assert!(matches!(again, matos_common::CoreError::Conflict(_)));

    let second = start(&world).await.unwrap();
    assert_ne!(second.turn.session_id, first.turn.session_id);
    assert_ne!(second.turn.workspace.branch, first.turn.workspace.branch);
    assert_eq!(second.turn.cli_session_id, None);
    assert!(second.turn.prompt.contains("Title: Implémente le parser"));
    let sessions = world
        .usecase
        .list_card_sessions(member, world.card_id)
        .await
        .unwrap();
    let statuses: Vec<_> = sessions
        .iter()
        .map(|s| (s.session.id.0, s.session.status))
        .collect();
    assert_eq!(
        statuses,
        [
            (second.turn.session_id, SessionStatus::Active),
            (first.turn.session_id, SessionStatus::Closed),
        ]
    );
}

#[tokio::test]
async fn a_reply_during_a_turn_starts_the_next_one_when_it_ends() {
    let Some(world) = world().await else {
        return;
    };
    announce(&world, &runner_name()).await;
    let first = start(&world).await.unwrap();
    world
        .usecase
        .comment_card(
            member(world.organization_id),
            world.card_id,
            "Et la doc ?".into(),
            None,
        )
        .await
        .unwrap();
    let done = world
        .usecase
        .finish_runner_turn(&finished(&first, Outcome::Failed), &settings())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.run.status, RunStatus::Failed);
    assert_eq!(done.run.failure.as_deref(), Some("Le parser est en place."));

    let next = world
        .usecase
        .start_runner_turn_on_reply(&done.run, &settings())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(next.turn.session_id, first.turn.session_id);
    assert!(next.turn.prompt.contains("Title: Implémente le parser"));
    assert!(next.turn.prompt.contains("Et la doc ?"));
}

#[tokio::test]
async fn a_turn_no_runner_took_fails_and_says_why() {
    let Some(world) = world().await else {
        return;
    };
    announce(&world, &runner_name()).await;
    let queued = start(&world).await.unwrap();
    sqlx::query("UPDATE runs SET created_at = now() - interval '2 minutes' WHERE id = $1")
        .bind(queued.run_id.0)
        .execute(&world.pool)
        .await
        .unwrap();

    let stale = world.usecase.stale_runner_turns(Utc::now()).await.unwrap();
    let mine = stale
        .iter()
        .find(|turn| turn.run_id == queued.run_id)
        .unwrap();
    let notice = world.usecase.fail_runner_turn(mine).await.unwrap();

    assert!(matches!(
        notice,
        Some(RunStreamNotice::Events { last: 1, .. })
    ));
    assert_eq!(status(&world, queued.run_id).await, RunStatus::Failed);
    let events = world
        .usecase
        .list_run_events(member(world.organization_id), queued.run_id, 0, 100)
        .await
        .unwrap();
    assert_eq!(events[0].kind, RunEventKind::System);
    assert_eq!(events[0].payload["text"], "Le runner n'a pas pris le tour.");
    assert_eq!(world.usecase.fail_runner_turn(mine).await.unwrap(), None);
}

#[tokio::test]
async fn a_running_turn_whose_runner_went_silent_is_stale() {
    let Some(world) = world().await else {
        return;
    };
    let runner = announce(&world, &runner_name()).await;
    let queued = start(&world).await.unwrap();
    world
        .usecase
        .accept_runner_turn(&TurnAccepted {
            run_id: queued.turn.run_id,
            session_id: queued.turn.session_id,
            runner_id: runner,
        })
        .await
        .unwrap();

    let now = Utc::now();
    let fresh = world.usecase.stale_runner_turns(now).await.unwrap();
    assert!(fresh.iter().all(|turn| turn.run_id != queued.run_id));
    let later = world
        .usecase
        .stale_runner_turns(now + Duration::seconds(91))
        .await
        .unwrap();
    let mine = later
        .iter()
        .find(|turn| turn.run_id == queued.run_id)
        .unwrap();
    assert_eq!(mine.reason, "Le runner ne donne plus signe de vie.");
}

#[tokio::test]
async fn a_turn_of_a_session_is_never_a_workers_run_and_can_be_cancelled_on_its_runner() {
    let Some(world) = world().await else {
        return;
    };
    let runner = announce(&world, &runner_name()).await;
    let queued = start(&world).await.unwrap();

    let pending = world
        .usecase
        .pending_runs(Utc::now(), 10_000)
        .await
        .unwrap();
    assert!(!pending.contains(&queued.run_id));
    assert!(
        world
            .usecase
            .claim_execution(queued.run_id, Utc::now(), None)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(status(&world, queued.run_id).await, RunStatus::Queued);

    let cancel = world
        .usecase
        .runner_cancel_of(world.organization_id, queued.run_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(cancel.runner_id, runner);
    assert_eq!(cancel.session_id, queued.turn.session_id);
    assert_eq!(
        world
            .usecase
            .runner_cancel_of(OrganizationId::new(), queued.run_id)
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn an_integration_waits_for_the_turn_then_for_its_runner_and_comments_its_answer() {
    let Some(world) = world().await else {
        return;
    };
    announce(&world, &runner_name()).await;
    let first = start(&world).await.unwrap();
    let session_id = matos_common::SessionId(first.turn.session_id);
    let member = member(world.organization_id);
    let settings = settings();
    let integrate = |request: IntegrateSession| {
        world.usecase.integrate_card_session(
            member.clone(),
            world.card_id,
            session_id,
            request,
            &settings,
        )
    };

    let busy = integrate(IntegrateSession::default()).await.unwrap_err();
    assert!(
        matches!(busy, matos_common::CoreError::Conflict(_)),
        "{busy:?}"
    );
    world
        .usecase
        .finish_runner_turn(&finished(&first, Outcome::Completed), &settings)
        .await
        .unwrap();

    let invalid = integrate(IntegrateSession {
        mode: None,
        target_branch: Some("-f main".into()),
    })
    .await
    .unwrap_err();
    assert!(matches!(invalid, matos_common::CoreError::Invalid(_)));

    let queued = integrate(IntegrateSession::default()).await.unwrap();
    let job = queued.job.clone();
    assert_eq!(job.session_id, first.turn.session_id);
    assert_eq!(job.runner_id, first.turn.runner_id);
    assert_eq!(job.mode, IntegrationMode::PullRequest, "the settings' mode");
    assert_eq!(job.target_branch, "main", "the session's base branch");
    assert_eq!(job.branch, first.turn.workspace.branch);
    assert_eq!(job.repository, "git@forge.test:acme/web.git");
    assert_eq!(job.title, "Implémente le parser");
    assert_eq!(queued.session.integration.pending, Some(job.integration_id));
    let waiting = integrate(IntegrateSession::default()).await.unwrap_err();
    assert!(matches!(waiting, matos_common::CoreError::Conflict(_)));

    let stale = SessionIntegrated {
        integration_id: Uuid::now_v7(),
        session_id: job.session_id,
        ok: true,
        mode: job.mode,
        url: Some("https://forge.test/acme/web/pull/1".into()),
        reason: None,
        head: Some("abc".into()),
    };
    assert_eq!(
        world
            .usecase
            .finish_session_integration(&stale)
            .await
            .unwrap(),
        None
    );
    let answer = SessionIntegrated {
        integration_id: job.integration_id,
        url: Some("https://forge.test/acme/web/pull/7".into()),
        ..stale
    };
    let done = world
        .usecase
        .finish_session_integration(&answer)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.run_id.0, first.turn.run_id);
    assert_eq!(done.actor.as_deref(), Some("agent:dev"));
    assert!(
        done.comment
            .ends_with("vers `main` : https://forge.test/acme/web/pull/7"),
        "{}",
        done.comment
    );
    let integration = &done.session.integration;
    assert_eq!(integration.pending, None);
    assert_eq!(integration.ok, Some(true));
    assert!(integration.integrated_at.is_some());
    assert_eq!(
        integration.url.as_deref(),
        Some("https://forge.test/acme/web/pull/7")
    );
    world.usecase.comment_integration(&done).await.unwrap();
    assert_eq!(
        world
            .usecase
            .finish_session_integration(&answer)
            .await
            .unwrap(),
        None,
        "an answer read twice is recorded once"
    );

    let direct = integrate(IntegrateSession {
        mode: Some(IntegrationMode::Direct),
        target_branch: Some("release".into()),
    })
    .await
    .unwrap();
    assert_eq!(direct.job.mode, IntegrationMode::Direct);
    assert_eq!(direct.job.target_branch, "release");
    let failed = world
        .usecase
        .finish_session_integration(&SessionIntegrated {
            integration_id: direct.job.integration_id,
            session_id: job.session_id,
            ok: false,
            mode: IntegrationMode::Direct,
            url: None,
            reason: Some("conflit avec release sur : README.md".into()),
            head: None,
        })
        .await
        .unwrap()
        .unwrap();
    assert!(failed.comment.starts_with("Intégration de `"));
    assert!(
        failed
            .comment
            .ends_with("conflit avec release sur : README.md")
    );
    let sessions = world
        .usecase
        .list_card_sessions(member.clone(), world.card_id)
        .await
        .unwrap();
    let integration = &sessions[0].session.integration;
    assert_eq!(integration.ok, Some(false));
    assert_eq!(
        integration.url.as_deref(),
        Some("https://forge.test/acme/web/pull/7"),
        "the last pull request stays"
    );
    assert_eq!(integration.target.as_deref(), Some("release"));
}

#[tokio::test]
async fn an_integration_unanswered_for_long_may_be_asked_again() {
    let Some(world) = world().await else {
        return;
    };
    announce(&world, &runner_name()).await;
    let first = start(&world).await.unwrap();
    world
        .usecase
        .finish_runner_turn(&finished(&first, Outcome::Completed), &settings())
        .await
        .unwrap();
    let session_id = matos_common::SessionId(first.turn.session_id);
    let settings = settings();
    let ask = || {
        world.usecase.integrate_card_session(
            member(world.organization_id),
            world.card_id,
            session_id,
            IntegrateSession::default(),
            &settings,
        )
    };
    let lost = ask().await.unwrap();
    sqlx::query(
        "UPDATE sessions SET integration_requested_at = now() - interval '11 minutes' WHERE id = $1",
    )
    .bind(session_id.0)
    .execute(&world.pool)
    .await
    .unwrap();

    let again = ask().await.unwrap();

    assert_ne!(again.job.integration_id, lost.job.integration_id);
}

fn reviewing(rounds: u32, allow_same_harness: bool) -> RunnerSettings {
    RunnerSettings {
        review: ReviewSettings {
            enabled: true,
            rounds,
            allow_same_harness,
        },
        ..settings()
    }
}

/// A runner with Claude signed in, and Codex as `codex` says.
async fn announce_both(world: &World, codex: Option<bool>) -> RunnerId {
    let runner_id = RunnerId::try_from(runner_name()).unwrap();
    let harness = |harness, signed_in| HarnessInfo {
        harness,
        version: Some("1.0".into()),
        signed_in,
    };
    world
        .usecase
        .record_runner_announcement(
            RunnerAnnounced {
                runner_id: runner_id.clone(),
                name: "machine".into(),
                harnesses: vec![
                    harness(Harness::Claude, Some(true)),
                    harness(Harness::Codex, codex),
                ],
                labels: vec![],
                heartbeat_secs: 30,
            },
            Utc::now(),
        )
        .await
        .unwrap();
    runner_id
}

fn verdict(turn: &matos_core::QueuedTurn, json: &str) -> TurnFinished {
    TurnFinished {
        summary: Some(format!("J'ai relu la branche.\n```json\n{json}\n```")),
        commits: vec![],
        ..finished(turn, Outcome::Completed)
    }
}

const OBJECTION: &str = r#"{"verdict": "changes_requested", "summary": "Il manque un test.", "objections": [{"file": "src/parser.rs", "line": 12, "text": "l'en-tête vide n'est pas testé"}], "criteria": [{"text": "Le parser lit l'en-tête", "met": true}]}"#;

async fn review_state(world: &World) -> matos_core::CardSession {
    world
        .usecase
        .list_card_sessions(member(world.organization_id), world.card_id)
        .await
        .unwrap()
        .remove(0)
}

#[tokio::test]
async fn the_loop_reviews_sends_objections_back_and_waits_once_the_rounds_run_out() {
    let Some(world) = world().await else {
        return;
    };
    announce_both(&world, Some(true)).await;
    let settings = reviewing(1, false);
    let first = world
        .usecase
        .start_runner_turn(
            member(world.organization_id),
            world.card_id,
            StartAgentRun {
                expected_version: version(&world).await,
                allow_writes: false,
                model: None,
            },
            RepositoryTarget::new("acme/web".parse().unwrap(), None).unwrap(),
            &settings,
        )
        .await
        .unwrap();
    world
        .usecase
        .record_cli_session(&SessionStarted {
            run_id: first.turn.run_id,
            session_id: first.turn.session_id,
            harness: Harness::Claude,
            cli_session_id: "auteur-1".into(),
        })
        .await
        .unwrap();

    let done = world
        .usecase
        .finish_runner_turn(&finished(&first, Outcome::Completed), &settings)
        .await
        .unwrap()
        .unwrap();
    let Some(LoopStep::Review(reviewer)) = done.next else {
        panic!("the committed work is to be reviewed: {:?}", done.next);
    };
    assert_eq!(reviewer.harness, Harness::Codex, "the other CLI reviews");
    assert!(!reviewer.reduced_independence);

    let review = world
        .usecase
        .continue_review_loop(&done, &settings)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(review.turn.session_id, first.turn.session_id);
    assert_eq!(review.turn.role, TurnRole::Reviewer);
    assert_eq!(review.turn.harness, Harness::Codex);
    assert_eq!(review.turn.cli_session_id, None, "a fresh CLI session");
    assert!(!review.turn.push);
    assert!(review.turn.prompt.contains("Implémente le parser"));
    let listed = review_state(&world).await;
    assert_eq!(listed.session.review.state, Some(ReviewState::Reviewing));
    assert!(
        world
            .usecase
            .request_session_review(
                member(world.organization_id),
                world.card_id,
                listed.session.id,
                &settings
            )
            .await
            .is_err(),
        "no second review while one runs"
    );

    let reviewed = world
        .usecase
        .finish_runner_turn(&verdict(&review, OBJECTION), &settings)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reviewed.next, Some(LoopStep::Correct));
    let comment = reviewed.comment.clone().unwrap();
    assert!(comment.starts_with("Relecture par Codex : 1 objection(s)."));
    assert!(comment.contains("`src/parser.rs:12` : l'en-tête vide n'est pas testé"));
    assert!(comment.contains("- [x] Le parser lit l'en-tête"));
    assert!(comment.contains("tour de correction 1 sur 1"));

    let correction = world
        .usecase
        .continue_review_loop(&reviewed, &settings)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(correction.turn.role, TurnRole::Author);
    assert_eq!(correction.turn.harness, Harness::Claude);
    assert_eq!(
        correction.turn.cli_session_id.as_deref(),
        Some("auteur-1"),
        "the author's own CLI session"
    );
    assert!(correction.turn.push);
    assert!(
        correction
            .turn
            .prompt
            .contains("1. `src/parser.rs:12` : l'en-tête vide n'est pas testé")
    );
    let listed = review_state(&world).await;
    assert_eq!(listed.session.review.state, Some(ReviewState::Correcting));
    assert_eq!(listed.session.review.rounds, 1);
    let last = listed.last_review.unwrap();
    assert_eq!(last.harness, Harness::Codex);
    assert_eq!(last.outcome.unwrap().verdict.unwrap().objections.len(), 1);

    let corrected = world
        .usecase
        .finish_runner_turn(&finished(&correction, Outcome::Completed), &settings)
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(corrected.next, Some(LoopStep::Review(_))));
    let second_review = world
        .usecase
        .continue_review_loop(&corrected, &settings)
        .await
        .unwrap()
        .unwrap();
    let still = world
        .usecase
        .finish_runner_turn(&verdict(&second_review, OBJECTION), &settings)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(still.next, None, "no round left");
    assert!(
        still
            .comment
            .unwrap()
            .contains("La session attend une décision")
    );
    let listed = review_state(&world).await;
    assert_eq!(
        listed.session.review.state,
        Some(ReviewState::WaitingDecision)
    );
    assert_eq!(listed.session.review.rounds, 1);
}

#[tokio::test]
async fn an_approval_ends_the_loop_and_a_persons_turn_takes_the_hand_back() {
    let Some(world) = world().await else {
        return;
    };
    announce_both(&world, Some(true)).await;
    let settings = reviewing(2, false);
    let first = start(&world).await.unwrap();
    let done = world
        .usecase
        .finish_runner_turn(&finished(&first, Outcome::Completed), &settings)
        .await
        .unwrap()
        .unwrap();
    let review = world
        .usecase
        .continue_review_loop(&done, &settings)
        .await
        .unwrap()
        .unwrap();

    let approved = world
        .usecase
        .finish_runner_turn(
            &verdict(&review, r#"{"verdict": "approved", "objections": []}"#),
            &settings,
        )
        .await
        .unwrap()
        .unwrap();

    assert_eq!(approved.next, None);
    assert!(
        approved
            .comment
            .unwrap()
            .starts_with("Relecture par Codex : travail approuvé.")
    );
    assert_eq!(
        review_state(&world).await.session.review.state,
        Some(ReviewState::Approved)
    );

    let next = start(&world).await.unwrap();
    assert_eq!(next.turn.role, TurnRole::Author);
    assert_ne!(
        next.turn.prompt, review.turn.prompt,
        "the review is not the session's previous turn for the author's prompt"
    );
    let listed = review_state(&world).await;
    assert_eq!(listed.session.review.state, None, "a person took the hand");
    assert_eq!(listed.session.review.rounds, 0);
}

#[tokio::test]
async fn objections_wait_when_a_person_replies_and_an_unreadable_verdict_waits_for_a_decision() {
    let Some(world) = world().await else {
        return;
    };
    announce_both(&world, Some(true)).await;
    let settings = reviewing(2, false);
    let first = start(&world).await.unwrap();
    let done = world
        .usecase
        .finish_runner_turn(&finished(&first, Outcome::Completed), &settings)
        .await
        .unwrap()
        .unwrap();
    let review = world
        .usecase
        .continue_review_loop(&done, &settings)
        .await
        .unwrap()
        .unwrap();
    let reviewed = world
        .usecase
        .finish_runner_turn(&verdict(&review, OBJECTION), &settings)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reviewed.next, Some(LoopStep::Correct));

    // A person's turn comes first: the objections are not sent.
    let human = start(&world).await.unwrap();
    assert_eq!(
        world
            .usecase
            .continue_review_loop(&reviewed, &settings)
            .await
            .unwrap(),
        None
    );
    assert_eq!(review_state(&world).await.session.review.state, None);

    let done = world
        .usecase
        .finish_runner_turn(&finished(&human, Outcome::Completed), &settings)
        .await
        .unwrap()
        .unwrap();
    let review = world
        .usecase
        .continue_review_loop(&done, &settings)
        .await
        .unwrap()
        .unwrap();
    let unreadable = world
        .usecase
        .finish_runner_turn(
            &TurnFinished {
                summary: Some("Tout me paraît bon.".into()),
                ..verdict(&review, "")
            },
            &settings,
        )
        .await
        .unwrap()
        .unwrap();

    assert_eq!(unreadable.next, None);
    assert!(unreadable.comment.unwrap().contains("sans verdict lisible"));
    let listed = review_state(&world).await;
    assert_eq!(
        listed.session.review.state,
        Some(ReviewState::WaitingDecision)
    );
    assert!(
        listed
            .last_review
            .unwrap()
            .outcome
            .unwrap()
            .verdict
            .is_err()
    );
}

#[tokio::test]
async fn without_an_independent_reviewer_a_person_reviews_unless_the_same_cli_is_allowed() {
    let Some(world) = world().await else {
        return;
    };
    announce_both(&world, None).await;
    let first = start(&world).await.unwrap();
    let alone = world
        .usecase
        .finish_runner_turn(&finished(&first, Outcome::Completed), &reviewing(2, false))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(alone.next, None);
    assert!(
        alone
            .comment
            .unwrap()
            .ends_with("la session attend une relecture humaine.")
    );
    let session_id = review_state(&world).await.session.id;
    assert_eq!(
        review_state(&world).await.session.review.state,
        Some(ReviewState::HumanReview)
    );
    assert!(matches!(
        world
            .usecase
            .request_session_review(
                member(world.organization_id),
                world.card_id,
                session_id,
                &reviewing(2, false)
            )
            .await,
        Err(matos_common::CoreError::Conflict(_))
    ));

    let allowed = reviewing(2, true);
    let requested = world
        .usecase
        .request_session_review(
            member(world.organization_id),
            world.card_id,
            session_id,
            &allowed,
        )
        .await
        .unwrap();
    assert_eq!(requested.queued.turn.harness, Harness::Claude);
    assert_eq!(requested.queued.turn.role, TurnRole::Reviewer);
    assert_eq!(requested.session.review.state, Some(ReviewState::Reviewing));
    assert!(
        !world
            .usecase
            .record_cli_session(&SessionStarted {
                run_id: requested.queued.turn.run_id,
                session_id: session_id.0,
                harness: Harness::Claude,
                cli_session_id: "relecteur".into(),
            })
            .await
            .unwrap(),
        "a reviewer's CLI session is not the session's"
    );
    let reviewed = world
        .usecase
        .finish_runner_turn(&verdict(&requested.queued, OBJECTION), &allowed)
        .await
        .unwrap()
        .unwrap();
    assert!(reviewed.comment.unwrap().contains("Indépendance réduite"));
    assert_eq!(review_state(&world).await.session.cli_session_id, None);
}

#[tokio::test]
async fn with_reviews_off_nothing_is_reviewed_and_a_review_asked_by_hand_sends_nothing_back() {
    let Some(world) = world().await else {
        return;
    };
    announce_both(&world, Some(true)).await;
    let first = start(&world).await.unwrap();
    let done = world
        .usecase
        .finish_runner_turn(&finished(&first, Outcome::Completed), &settings())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(done.next, None);
    assert_eq!(review_state(&world).await.session.review.state, None);

    let session_id = review_state(&world).await.session.id;
    let requested = world
        .usecase
        .request_session_review(
            member(world.organization_id),
            world.card_id,
            session_id,
            &settings(),
        )
        .await
        .unwrap();
    assert_eq!(requested.queued.turn.harness, Harness::Codex);
    let reviewed = world
        .usecase
        .finish_runner_turn(&verdict(&requested.queued, OBJECTION), &settings())
        .await
        .unwrap()
        .unwrap();

    assert_eq!(reviewed.next, None);
    assert_eq!(
        review_state(&world).await.session.review.state,
        Some(ReviewState::ChangesRequested)
    );
}

#[tokio::test]
async fn a_read_only_agent_takes_no_turn_since_a_turn_pushes() {
    let Some(world) = world().await else {
        return;
    };
    announce(&world, &runner_name()).await;
    sqlx::query("UPDATE agents SET config = '{\"autonomy\": \"read_only\"}' WHERE id = $1")
        .bind(world.agent_id.0)
        .execute(&world.pool)
        .await
        .unwrap();

    let refused = start(&world).await.unwrap_err();

    assert!(matches!(
        refused,
        AgentRunError::Refused(AgentRunRefusal::AgentReadOnly)
    ));
}

#[tokio::test]
async fn the_model_of_the_card_reaches_the_runner_and_chooses_its_cli() {
    let Some(world) = world().await else {
        return;
    };
    announce_both(&world, Some(true)).await;
    let mut edit = EditCard::new(version(&world).await);
    edit.model = Change::Set("gpt-6.1-sol".into());
    world
        .usecase
        .edit_card(member(world.organization_id), world.card_id, edit)
        .await
        .unwrap();

    let queued = start(&world).await.unwrap();

    assert_eq!(queued.turn.harness, Harness::Codex);
    assert_eq!(queued.turn.model.as_deref(), Some("gpt-6.1-sol"));
}
