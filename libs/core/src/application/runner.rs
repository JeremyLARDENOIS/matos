//! The runner path: a turn of a session is queued here and sent to its
//! runner by the API; the runner's reports come back through the use cases
//! below, which keep the run, its thread and the session up to date.

use chrono::{DateTime, SubsecRound, Utc};
use matos_common::{AgentId, CardCommentId, CardId, CoreError, OrganizationId, RunId, SessionId};
use matos_events::run::{RunFinished, RunStarted};
use matos_macros::transactional;
use matos_runner_protocol::{
    IntegrationMode, Limits, Outcome, RunnerAnnounced, SessionIntegrate, SessionIntegrated,
    SessionStarted, TurnAccepted, TurnCancel, TurnEvent, TurnFinished, TurnLimited, TurnRole,
    TurnStart, Workspace,
};

use super::{
    MatosUseCase,
    agent_run::{asked_model, assignee_autonomy, delegating_parents, holder_of},
    execute_pipeline::card_block,
};
use crate::{
    domain::{
        agent_task::{
            AgentRunError, AgentRunRefusal, AgentTask, RepositoryTarget, StartAgentRun, actor_of,
            delegated_access::{Delegator, delegated, may_work_on},
            ports::AgentTaskRepository,
        },
        authorization::{AccessRequest, Action, ResourceKind, Subject, require},
        card::{
            Card, CardComment,
            ports::{CardCommentRepository, CardRepository},
        },
        crew::{CrewAgent, ports::CrewRepository},
        event::ports::EventEmitter,
        execution::RepositoryRef,
        provider::ports::ModelAssignmentRepository,
        run::{
            Run, RunStatus, RunSubject,
            event::{EVENTS_MAX_PER_RUN, RunEventDraft, SequencedRunEvent},
            ports::{RunEventRepository, RunRepository},
            stream::RunStreamNotice,
        },
        runner::{
            Runner, RunnerHarness, RunnerSettings,
            ports::RunnerRepository,
            runner_harness_of,
            turn::{TurnEventEffect, effect_of, finished_comment, limited_text, push_text},
        },
        session::{
            Session, SessionOwner, SessionStatus,
            ports::{IntegrationOutcome, IntegrationRequest, SessionRepository, StaleTurn},
            review::{
                AfterAuthor, AuthorTurn, HUMAN_REVIEW_NOTE, ReviewLoop, ReviewOutcome, ReviewState,
                Reviewer, SessionReview, after_author, after_review, choose_reviewer,
                parse_verdict, review_comment,
            },
            service::SessionService,
            valid_branch_name,
        },
    },
    infrastructure::{
        agent_task::postgres::PgAgentTaskRepository, postgres::SharedTx,
        run::events::PgRunEventRepository, session::postgres::PgSessionRepository,
    },
};

/// A queued run with no `turn.accepted` after this long was lost on its way
/// to the runner, or the runner is gone.
pub const ACCEPT_WITHIN_SECS: i64 = 60;

/// What a person wrote on the card, as the runner's CLI reads it on a later
/// turn: the session already holds the task.
const CONTINUE_PROMPT: &str = "Poursuis la tâche.";

type Stored<T> = Result<Result<T, AgentRunRefusal>, CoreError>;

/// A turn the API queued and must now send to its runner.
#[derive(Debug, Clone, PartialEq)]
pub struct QueuedTurn {
    pub run_id: RunId,
    pub turn: TurnStart,
}

/// What a turn's end leaves to do once it is recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinishedTurn {
    pub run: Run,
    pub card_id: CardId,
    pub session_id: SessionId,
    pub actor: Option<String>,
    pub comment: Option<String>,
    /// The push's note in the run's thread, to show live.
    pub notice: Option<RunStreamNotice>,
    /// What the review loop does next, unless a person's reply comes first.
    pub next: Option<LoopStep>,
}

/// The review loop's next turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopStep {
    /// A reviewer looks at the author's new version.
    Review(Reviewer),
    /// The objections of the latest review go back to the author.
    Correct,
}

/// A card's session, as people see it: its review loop settled, and its
/// latest review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardSession {
    pub session: Session,
    pub last_review: Option<SessionReview>,
}

/// What the person asks of an integration; unset fields take the API's
/// settings.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IntegrateSession {
    pub mode: Option<IntegrationMode>,
    pub target_branch: Option<String>,
}

/// An integration asked, and the job that asks it of the session's runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedIntegration {
    pub session: Session,
    pub job: SessionIntegrate,
}

/// What an answered integration leaves to do: the comment on its card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegratedSession {
    pub session: Session,
    /// The session's latest turn, which the comment is posted under.
    pub run_id: RunId,
    pub actor: Option<String>,
    pub comment: String,
}

/// Where a turn's thread stands: live text goes after `last_seq`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TurnPosition {
    pub organization_id: OrganizationId,
    pub last_seq: i64,
}

impl MatosUseCase {
    #[transactional(runner)]
    pub async fn record_runner_announcement(
        &self,
        announcement: RunnerAnnounced,
        now: DateTime<Utc>,
    ) -> Result<Runner, CoreError> {
        let mut runner_repository = runner_repository;
        let runner = Runner::announced(announcement, now.trunc_subsecs(6));
        runner_repository.upsert(&runner).await?;
        Ok(runner)
    }

    /// The runners that ever announced themselves, by id. Whoever may read
    /// the agents may read them: they choose where an agent runs.
    #[transactional(runner, authz)]
    pub async fn list_runners(&self, subject: Subject) -> Result<Vec<Runner>, CoreError> {
        require(
            authz,
            AccessRequest::new(subject, Action::AgentRead, ResourceKind::Agent, None),
        )
        .await?;
        let mut runner_repository = runner_repository;
        runner_repository.list().await
    }

    /// The card's sessions, newest first.
    #[transactional(card, session, authz)]
    pub async fn list_card_sessions(
        &self,
        subject: Subject,
        card_id: CardId,
    ) -> Result<Vec<CardSession>, CoreError> {
        let organization_id = subject.organization_id;
        require(
            authz,
            AccessRequest::new(
                subject,
                Action::CardRead,
                ResourceKind::Card,
                Some(card_id.0),
            ),
        )
        .await?;
        let mut card_repository = card_repository;
        let mut session_repository = session_repository;
        card_repository
            .find(organization_id, card_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        let sessions = session_repository
            .list_of_card(organization_id, card_id)
            .await?;
        let mut listed = Vec::with_capacity(sessions.len());
        for mut session in sessions {
            if session.review.state.is_some_and(ReviewState::is_going) {
                let going = session_repository.has_unfinished_turn(session.id).await?;
                session.review = session.review.settled(going);
            }
            let last_review = session_repository.latest_review(session.id).await?;
            listed.push(CardSession {
                session,
                last_review,
            });
        }
        Ok(listed)
    }

    #[transactional(session)]
    pub async fn session_of_run(&self, run_id: RunId) -> Result<Option<Session>, CoreError> {
        let mut session_repository = session_repository;
        session_repository.of_run(run_id).await
    }

    /// Ends an active session of the card on purpose ("start over"): the
    /// card's next turn opens a new one, with a new workspace and branch.
    /// Whoever may start the card's agent may do it, once no turn of the
    /// session is queued or running.
    #[transactional(card, session, authz)]
    pub async fn close_card_session(
        &self,
        subject: Subject,
        card_id: CardId,
        id: SessionId,
    ) -> Result<Session, CoreError> {
        let organization_id = subject.organization_id;
        let ceiling = assignee_autonomy(&tx, organization_id, card_id).await?;
        require(
            authz,
            AccessRequest::new(
                subject,
                Action::AgentRun {
                    autonomy: ceiling,
                    allow_writes: false,
                },
                ResourceKind::Card,
                Some(card_id.0),
            ),
        )
        .await?;
        let mut card_repository = card_repository;
        let mut session_repository = session_repository;
        card_repository
            .find(organization_id, card_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        let mut session = session_repository
            .find(id)
            .await?
            .filter(|session| {
                session.organization_id == organization_id && session.card_id == card_id
            })
            .ok_or(CoreError::NotFound)?;
        if session.status != SessionStatus::Active {
            return Err(CoreError::Conflict("la session est déjà close".into()));
        }
        if session_repository.has_unfinished_turn(id).await? {
            return Err(CoreError::Conflict(
                "un tour de la session est en cours : interrompez-le d'abord".into(),
            ));
        }
        session_repository
            .set_status(id, SessionStatus::Closed)
            .await?;
        session.status = SessionStatus::Closed;
        Ok(session)
    }

    /// Asks the session's runner to integrate its branch: by pull request or
    /// by a direct push, into the target branch. Whoever may start the
    /// card's agent may do it, once no turn of the session is going and no
    /// other integration waits for its answer. The caller sends the job once
    /// this has committed.
    #[transactional(card, session, run, authz)]
    pub async fn integrate_card_session(
        &self,
        subject: Subject,
        card_id: CardId,
        id: SessionId,
        request: IntegrateSession,
        settings: &RunnerSettings,
    ) -> Result<QueuedIntegration, CoreError> {
        let organization_id = subject.organization_id;
        let ceiling = assignee_autonomy(&tx, organization_id, card_id).await?;
        require(
            authz,
            AccessRequest::new(
                subject,
                Action::AgentRun {
                    autonomy: ceiling,
                    allow_writes: false,
                },
                ResourceKind::Card,
                Some(card_id.0),
            ),
        )
        .await?;
        let mut card_repository = card_repository;
        let mut session_repository = session_repository;
        let mut run_repository = run_repository;
        let card = card_repository
            .find(organization_id, card_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        let mut session = session_repository
            .find(id)
            .await?
            .filter(|session| {
                session.organization_id == organization_id && session.card_id == card_id
            })
            .ok_or(CoreError::NotFound)?;
        if session.status != SessionStatus::Active {
            return Err(CoreError::Conflict("la session est close".into()));
        }
        if session_repository.has_unfinished_turn(id).await? {
            return Err(CoreError::Conflict(
                "un tour de la session est en cours : attendez sa fin pour intégrer".into(),
            ));
        }
        let now = Utc::now().trunc_subsecs(6);
        if session.integration.is_waiting(now) {
            return Err(CoreError::Conflict(
                "une intégration de la session attend déjà la réponse du runner".into(),
            ));
        }
        let Some(turn) = session_repository.latest_turn(id).await? else {
            return Err(CoreError::Conflict(
                "la session n'a pas encore travaillé : rien à intégrer".into(),
            ));
        };
        let Some(RunSubject::Card {
            repository,
            base_branch,
            ..
        }) = run_repository
            .find(organization_id, turn)
            .await?
            .map(|overview| overview.run.subject)
        else {
            return Err(CoreError::Internal(format!(
                "the turn {turn} of session {id} has no repository"
            )));
        };
        let target = request
            .target_branch
            .map(|target| target.trim().to_owned())
            .filter(|target| !target.is_empty())
            .or_else(|| settings.target_branch.clone())
            .unwrap_or(base_branch);
        if !valid_branch_name(&target) {
            return Err(CoreError::Invalid(format!(
                "« {target} » n'est pas un nom de branche valide"
            )));
        }
        if target == session.branch {
            return Err(CoreError::Invalid(
                "la branche cible est la branche de la session".into(),
            ));
        }
        let mode = request.mode.unwrap_or(settings.integration_mode);
        let integration = IntegrationRequest {
            id: uuid::Uuid::now_v7(),
            at: now,
            mode,
            target: target.clone(),
        };
        session_repository
            .request_integration(id, &integration)
            .await?;
        session.integration.pending = Some(integration.id);
        session.integration.requested_at = Some(now);
        session.integration.mode = Some(mode);
        session.integration.target = Some(target.clone());
        let title = card.title.as_str().to_owned();
        let body = format!(
            "Travail de la tâche matos « {title} », fait par un agent sur la branche `{}`.",
            session.branch
        );
        Ok(QueuedIntegration {
            job: SessionIntegrate {
                integration_id: integration.id,
                session_id: id.0,
                runner_id: session.runner_id.clone(),
                repository: settings.clone_url(&repository.to_string()),
                branch: session.branch.clone(),
                mode,
                target_branch: target,
                title,
                body,
            },
            session,
        })
    }

    /// Records the runner's answer to an integration. `None` when it is not
    /// the one the session waits for: a duplicate, or an answer that came
    /// after the request was given up and asked again.
    #[transactional(session, crew_agent)]
    pub async fn finish_session_integration(
        &self,
        integrated: &SessionIntegrated,
    ) -> Result<Option<IntegratedSession>, CoreError> {
        let mut session_repository = session_repository;
        let mut crew_agent_repository = crew_agent_repository;
        let id = SessionId(integrated.session_id);
        let reason = integrated
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .map(str::to_owned);
        let outcome = IntegrationOutcome {
            ok: integrated.ok,
            at: Utc::now().trunc_subsecs(6),
            url: integrated.url.clone().filter(|_| integrated.ok),
            reason: reason.clone(),
        };
        if !session_repository
            .finish_integration(id, integrated.integration_id, &outcome)
            .await?
        {
            return Ok(None);
        }
        let session = session_repository
            .find(id)
            .await?
            .ok_or_else(|| CoreError::Internal(format!("session {id} vanished")))?;
        let Some(run_id) = session_repository.latest_turn(id).await? else {
            return Ok(None);
        };
        let actor = crew_agent_repository
            .find(session.organization_id, session.agent_id)
            .await?
            .map(|agent| actor_of(agent.slug.as_str()));
        let target = session.integration.target.as_deref().unwrap_or("?");
        let comment = integrated_comment(integrated, &session.branch, target, reason.as_deref());
        Ok(Some(IntegratedSession {
            session,
            run_id,
            actor,
            comment,
        }))
    }

    /// Posts the comment an answered integration leaves on its card.
    pub async fn comment_integration(
        &self,
        integrated: &IntegratedSession,
    ) -> Result<CardCommentId, CoreError> {
        self.comment_card_as_executor(
            integrated.run_id,
            integrated.session.card_id,
            integrated.actor.clone(),
            integrated.comment.clone(),
        )
        .await
    }

    /// Records that the runner lost the session's workspace.
    #[transactional(session)]
    pub async fn mark_session_lost(&self, id: SessionId) -> Result<(), CoreError> {
        let mut session_repository = session_repository;
        session_repository.set_status(id, SessionStatus::Lost).await
    }

    /// Queues a turn of the card's agent on a runner, in the card's session
    /// for that agent (opened on the first turn), and returns the message to
    /// send to that runner. The caller sends it once this has committed.
    pub async fn start_runner_turn(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
        target: RepositoryTarget,
        settings: &RunnerSettings,
    ) -> Result<QueuedTurn, AgentRunError> {
        Ok(self
            .store_runner_turn(subject, card_id, command, target, settings)
            .await??)
    }

    #[transactional(
        card,
        card_comment,
        crew_agent,
        run,
        session,
        runner,
        model_assignment,
        emitter,
        authz
    )]
    async fn store_runner_turn(
        &self,
        subject: Subject,
        card_id: CardId,
        command: StartAgentRun,
        target: RepositoryTarget,
        settings: &RunnerSettings,
    ) -> Stored<QueuedTurn> {
        let mut card_repository = card_repository;
        let mut card_comment_repository = card_comment_repository;
        let mut crew_agent_repository = crew_agent_repository;
        let mut run_repository = run_repository;
        let mut session_repository = session_repository;
        let mut model_assignment_repository = model_assignment_repository;
        let organization_id = subject.organization_id;
        let ceiling = assignee_autonomy(&tx, organization_id, card_id).await?;
        require(
            authz,
            AccessRequest::new(
                subject.clone(),
                Action::AgentRun {
                    autonomy: ceiling,
                    allow_writes: command.allow_writes,
                },
                ResourceKind::Card,
                Some(card_id.0),
            ),
        )
        .await?;
        let card = card_repository
            .find(organization_id, card_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        card.ensure_version(command.expected_version)?;
        let Some(agent_id) = card.attributes.assignee_agent_id else {
            return Ok(Err(AgentRunRefusal::NoAssignee));
        };
        let Some(agent) = crew_agent_repository
            .find(organization_id, agent_id)
            .await?
        else {
            return Ok(Err(AgentRunRefusal::NoAssignee));
        };
        if agent.archived {
            return Ok(Err(AgentRunRefusal::AgentArchived));
        }
        if agent.paused {
            return Ok(Err(AgentRunRefusal::AgentPaused));
        }
        // A turn commits and pushes the session's branch.
        if !agent.autonomy().permits_approved_writes() {
            return Ok(Err(AgentRunRefusal::AgentReadOnly));
        }
        if let Some(spent) = self.spent_budget_of(&tx, &agent).await? {
            return Ok(Err(AgentRunRefusal::BudgetSpent(holder_of(&spent, &agent))));
        }
        if !granted(&tx, organization_id, &card, &agent, &target).await? {
            return Ok(Err(AgentRunRefusal::RepositoryNotGranted(
                target.repository.to_string(),
            )));
        }
        let model = asked_model(command.model.as_deref(), &card).map(str::to_owned);
        let harness_model = model.as_deref().unwrap_or(&agent.model);
        let Some(harness) = runner_harness_of(harness_model) else {
            return Ok(Err(AgentRunRefusal::HarnessNotSupported(
                harness_model.to_owned(),
            )));
        };
        if run_repository.has_active_execution(card_id).await? {
            return Err(CoreError::Conflict("execution_already_active".into()));
        }
        let now = Utc::now().trunc_subsecs(6);
        let owner = SessionOwner {
            organization_id,
            card_id,
            agent_id: agent.id,
        };
        let turn = match SessionService::new(PgSessionRepository::new(&tx), runner_repository)
            .find_or_open(owner, &agent, harness, now)
            .await?
        {
            Ok(turn) => turn,
            Err(refusal) => return Ok(Err(AgentRunRefusal::NoRunner(refusal.to_string()))),
        };
        let session = turn.session;
        let previous_turn = session_repository.last_turn_queued_at(session.id).await?;
        let comments = card_comment_repository
            .list(organization_id, card_id)
            .await?;
        let prompt = prompt_of(&card, &comments, &session, previous_turn);
        let base_branch = target
            .base_branch
            .clone()
            .unwrap_or_else(|| settings.default_base_branch.clone());
        // A person's turn takes the hand back from the review loop.
        if session.review != ReviewLoop::default() {
            session_repository
                .set_review(session.id, &ReviewLoop::default())
                .await?;
        }
        let instructions = Some(agent.instructions.trim())
            .filter(|instructions| !instructions.is_empty())
            .map(str::to_owned);
        let queued = queue_turn(
            &tx,
            &mut run_repository,
            &mut session_repository,
            &mut model_assignment_repository,
            emitter,
            NewTurn {
                harness: session.harness,
                cli_session_id: session.cli_session_id.clone(),
                session,
                card_id,
                agent_id: agent.id,
                repository: target.repository.clone(),
                base_branch,
                initiated_by: subject.id.clone(),
                allow_writes: command.allow_writes,
                model,
                role: TurnRole::Author,
                prompt,
                instructions,
            },
            settings,
            now,
        )
        .await?;
        Ok(Ok(queued))
    }

    /// Starts the next turn when someone replied on the card while `run`, a
    /// turn of a session, was going: the reply would otherwise wait for a
    /// click. `None` when nobody did, or the card cannot take a turn now.
    pub async fn start_runner_turn_on_reply(
        &self,
        run: &Run,
        settings: &RunnerSettings,
    ) -> Result<Option<QueuedTurn>, AgentRunError> {
        let RunSubject::Card {
            card_id,
            repository,
            base_branch,
            ..
        } = &run.subject
        else {
            return Ok(None);
        };
        let Some((subject, version)) = self.unread_reply(run, *card_id).await? else {
            return Ok(None);
        };
        let target = RepositoryTarget {
            repository: repository.clone(),
            base_branch: Some(base_branch.clone()),
            extra_repositories: Default::default(),
        };
        let command = StartAgentRun {
            expected_version: version,
            allow_writes: false,
            model: None,
        };
        match self
            .start_runner_turn(subject, *card_id, command, target, settings)
            .await
        {
            Ok(turn) => Ok(Some(turn)),
            Err(AgentRunError::Core(CoreError::Conflict(_))) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The runner took the turn: the run is running.
    #[transactional(run, session, emitter)]
    pub async fn accept_runner_turn(&self, accepted: &TurnAccepted) -> Result<bool, CoreError> {
        let mut run_repository = run_repository;
        let mut session_repository = session_repository;
        let run_id = RunId(accepted.run_id);
        let Some(organization_id) =
            lock_turn_of(&mut session_repository, run_id, accepted.session_id).await?
        else {
            return Ok(false);
        };
        let Some(mut run) = run_repository
            .find(organization_id, run_id)
            .await?
            .map(|overview| overview.run)
        else {
            return Ok(false);
        };
        if run.status != RunStatus::Queued {
            return Ok(false);
        }
        let now = Utc::now();
        run.start(now)?;
        run_repository.save(&run, Some(now)).await?;
        emitter.emit(&RunStarted {
            run_id: run.id.0,
            organization_id: run.organization_id.0,
            resumed: false,
        })?;
        Ok(true)
    }

    /// The CLI opened its own session: the next turns resume it.
    #[transactional(session)]
    pub async fn record_cli_session(&self, started: &SessionStarted) -> Result<bool, CoreError> {
        let mut session_repository = session_repository;
        let id = SessionId(started.session_id);
        let Some(session) = session_repository.find(id).await? else {
            return Ok(false);
        };
        // A reviewer's CLI session is never the one the author resumes.
        if session.harness != started.harness
            || session_repository
                .review_of_run(RunId(started.run_id))
                .await?
                .is_some()
        {
            return Ok(false);
        }
        session_repository
            .record_cli_session(id, &started.cli_session_id)
            .await?;
        Ok(true)
    }

    /// Stores what the agent did in the run's thread. `seq` comes from the
    /// runner, so an event received twice is stored once. `None` for an
    /// event that is not stored, or of an unknown turn.
    #[transactional(session, run_event)]
    pub async fn record_runner_turn_event(
        &self,
        event: &TurnEvent,
    ) -> Result<Option<RunStreamNotice>, CoreError> {
        let mut session_repository = session_repository;
        let mut run_event_repository = run_event_repository;
        let TurnEventEffect::Store(draft) = effect_of(&event.event) else {
            return Ok(None);
        };
        let Ok(seq) = i64::try_from(event.seq) else {
            return Ok(None);
        };
        if !(1..=EVENTS_MAX_PER_RUN).contains(&seq) {
            return Ok(None);
        }
        let run_id = RunId(event.run_id);
        let Some(session) = session_repository.of_run(run_id).await? else {
            return Ok(None);
        };
        if session.id.0 != event.session_id {
            return Ok(None);
        }
        run_event_repository
            .append(
                session.organization_id,
                run_id,
                &[SequencedRunEvent { seq, draft }],
            )
            .await?;
        Ok(Some(RunStreamNotice::Events {
            run: run_id.0,
            org: session.organization_id.0,
            last: seq,
        }))
    }

    /// Where the turn's thread stands, for its live text; `None` for a run
    /// that is not a turn of a session.
    #[transactional(session, run_event)]
    pub async fn runner_turn_position(
        &self,
        run_id: RunId,
    ) -> Result<Option<TurnPosition>, CoreError> {
        let mut session_repository = session_repository;
        let mut run_event_repository = run_event_repository;
        let Some(session) = session_repository.of_run(run_id).await? else {
            return Ok(None);
        };
        Ok(Some(TurnPosition {
            organization_id: session.organization_id,
            last_seq: run_event_repository.last_seq(run_id).await?,
        }))
    }

    /// The provider refused the turn: the thread says why. `turn.finished`
    /// follows and ends the run.
    #[transactional(run, session, run_event)]
    pub async fn record_turn_limited(
        &self,
        limited: &TurnLimited,
    ) -> Result<Option<RunStreamNotice>, CoreError> {
        let mut run_repository = run_repository;
        let mut session_repository = session_repository;
        let run_id = RunId(limited.run_id);
        let Some(organization_id) =
            lock_turn_of(&mut session_repository, run_id, limited.session_id).await?
        else {
            return Ok(None);
        };
        let going = run_repository
            .find(organization_id, run_id)
            .await?
            .is_some_and(|overview| {
                matches!(overview.run.status, RunStatus::Queued | RunStatus::Running)
            });
        if !going {
            return Ok(None);
        }
        system_event(
            run_event_repository,
            organization_id,
            run_id,
            limited_text(limited.kind, limited.resets_at),
        )
        .await
    }

    /// Ends the turn as the runner reports it. `None` when the run already
    /// ended: cancelled from the console, failed by the liveness check, or
    /// this report is a duplicate.
    #[transactional(run, session, runner, crew_agent, run_event, emitter)]
    pub async fn finish_runner_turn(
        &self,
        finished: &TurnFinished,
        settings: &RunnerSettings,
    ) -> Result<Option<FinishedTurn>, CoreError> {
        let mut run_repository = run_repository;
        let mut session_repository = session_repository;
        let mut runner_repository = runner_repository;
        let mut crew_agent_repository = crew_agent_repository;
        let run_id = RunId(finished.run_id);
        let Some(organization_id) =
            lock_turn_of(&mut session_repository, run_id, finished.session_id).await?
        else {
            return Ok(None);
        };
        let Some(mut run) = run_repository
            .find(organization_id, run_id)
            .await?
            .map(|overview| overview.run)
        else {
            return Ok(None);
        };
        let Some(card_id) = run.subject.card_id() else {
            return Ok(None);
        };
        let now = Utc::now();
        match run.status {
            RunStatus::Queued => run.start(now)?,
            RunStatus::Running => {}
            RunStatus::Paused | RunStatus::Succeeded | RunStatus::Failed | RunStatus::Cancelled => {
                return Ok(None);
            }
        }
        let summary = finished
            .summary
            .as_deref()
            .map(str::trim)
            .filter(|summary| !summary.is_empty());
        match finished.outcome {
            Outcome::Completed => run.succeed(now)?,
            Outcome::Failed => run.fail(
                summary
                    .unwrap_or("Le tour a échoué sur le runner.")
                    .to_owned(),
                now,
            )?,
            Outcome::Cancelled => run.cancel(now, "Arrêté sur le runner".to_owned())?,
        }
        run_repository.save(&run, Some(now)).await?;
        emitter.emit(&RunFinished {
            run_id: run.id.0,
            organization_id: run.organization_id.0,
            status: run.status.as_str().to_owned(),
            failure: run.failure.clone(),
        })?;
        let session_id = SessionId(finished.session_id);
        session_repository.touch(session_id, now).await?;
        let session = session_repository
            .find(session_id)
            .await?
            .ok_or_else(|| CoreError::Internal(format!("session {session_id} vanished")))?;
        let actor = crew_agent_repository
            .find(organization_id, session.agent_id)
            .await?
            .map(|agent| actor_of(agent.slug.as_str()));
        let (comment, next) = match session_repository.review_of_run(run_id).await? {
            Some(review) => {
                let verdict = match finished.outcome {
                    Outcome::Completed => parse_verdict(summary.unwrap_or_default()),
                    Outcome::Failed => Err(format!(
                        "la relecture a échoué : {}",
                        summary.unwrap_or("raison inconnue")
                    )),
                    Outcome::Cancelled => Err("la relecture a été interrompue".to_owned()),
                };
                session_repository
                    .finish_review(
                        run_id,
                        &ReviewOutcome {
                            head: finished.head.clone(),
                            verdict: verdict.clone(),
                            finished_at: now,
                        },
                    )
                    .await?;
                let after = after_review(&session.review, &verdict, &settings.review);
                session_repository
                    .set_review(session_id, &after.review)
                    .await?;
                let comment = review_comment(
                    review.harness,
                    review.reduced_independence,
                    &verdict,
                    &after.review,
                    &settings.review,
                );
                (Some(comment), after.correct.then_some(LoopStep::Correct))
            }
            None => {
                let mut comment = match finished.outcome {
                    Outcome::Cancelled => None,
                    Outcome::Completed | Outcome::Failed => finished_comment(
                        summary,
                        &session.branch,
                        &finished.commits,
                        finished.push.as_ref(),
                    ),
                };
                let turn = AuthorTurn {
                    completed: finished.outcome == Outcome::Completed,
                    cancelled: finished.outcome == Outcome::Cancelled,
                    committed: !finished.commits.is_empty(),
                    push_failed: finished.push.as_ref().is_some_and(|push| !push.pushed),
                };
                let mut note = None;
                let mut next = None;
                match after_author(&session.review, turn, &settings.review) {
                    AfterAuthor::Keep => {}
                    AfterAuthor::Review if session.status == SessionStatus::Active => {
                        let announced = runner_repository
                            .find(&session.runner_id)
                            .await?
                            .map(|runner| runner.harnesses)
                            .unwrap_or_default();
                        match choose_reviewer(
                            session.harness,
                            &announced,
                            settings.review.allow_same_harness,
                        ) {
                            Some(reviewer) => next = Some(LoopStep::Review(reviewer)),
                            None => {
                                session_repository
                                    .set_review(
                                        session_id,
                                        &ReviewLoop {
                                            state: Some(ReviewState::HumanReview),
                                            rounds: session.review.rounds,
                                            reason: None,
                                        },
                                    )
                                    .await?;
                                note = Some(HUMAN_REVIEW_NOTE.to_owned());
                            }
                        }
                    }
                    AfterAuthor::Review => {}
                    AfterAuthor::Wait(waiting) => {
                        note = Some(format!(
                            "La session attend une décision : {}.",
                            waiting.reason.as_deref().unwrap_or("raison inconnue")
                        ));
                        session_repository.set_review(session_id, &waiting).await?;
                    }
                }
                if let Some(note) = note {
                    comment = Some(match comment {
                        Some(body) => format!("{body}\n\n{note}"),
                        None => note,
                    });
                }
                (comment, next)
            }
        };
        let notice = match &finished.push {
            Some(push) => {
                system_event(
                    run_event_repository,
                    organization_id,
                    run_id,
                    push_text(push),
                )
                .await?
            }
            None => None,
        };
        Ok(Some(FinishedTurn {
            run,
            card_id,
            session_id,
            actor,
            comment,
            notice,
            next,
        }))
    }

    /// Posts the comment a finished turn leaves on its card.
    pub async fn comment_finished_turn(
        &self,
        finished: &FinishedTurn,
    ) -> Result<Option<CardCommentId>, CoreError> {
        let Some(body) = &finished.comment else {
            return Ok(None);
        };
        self.comment_card_as_executor(
            finished.run.id,
            finished.card_id,
            finished.actor.clone(),
            body.clone(),
        )
        .await
        .map(Some)
    }

    /// The turns whose runner did not take them in time or went silent.
    #[transactional(session)]
    pub async fn stale_runner_turns(
        &self,
        now: DateTime<Utc>,
    ) -> Result<Vec<StaleTurn>, CoreError> {
        let mut session_repository = session_repository;
        session_repository
            .stale_turns(now - chrono::Duration::seconds(ACCEPT_WITHIN_SECS), now)
            .await
    }

    /// Fails a turn the liveness check gave up on, saying why in its thread.
    /// `None` when it ended meanwhile.
    #[transactional(run, session, run_event, emitter)]
    pub async fn fail_runner_turn(
        &self,
        stale: &StaleTurn,
    ) -> Result<Option<RunStreamNotice>, CoreError> {
        let mut run_repository = run_repository;
        let mut session_repository = session_repository;
        let Some((organization_id, _)) = session_repository.lock_turn(stale.run_id).await? else {
            return Ok(None);
        };
        let Some(mut run) = run_repository
            .find(organization_id, stale.run_id)
            .await?
            .map(|overview| overview.run)
        else {
            return Ok(None);
        };
        if !matches!(run.status, RunStatus::Queued | RunStatus::Running) {
            return Ok(None);
        }
        let now = Utc::now();
        run.fail(stale.reason.clone(), now)?;
        run_repository.save(&run, Some(now)).await?;
        stop_loop_of_failed_turn(&mut session_repository, run.id, &stale.reason, now).await?;
        emitter.emit(&RunFinished {
            run_id: run.id.0,
            organization_id: run.organization_id.0,
            status: run.status.as_str().to_owned(),
            failure: run.failure.clone(),
        })?;
        system_event(
            run_event_repository,
            organization_id,
            run.id,
            stale.reason.clone(),
        )
        .await
    }

    /// The message that stops a turn on its runner; `None` for a run that is
    /// not a turn of a session of the organization.
    #[transactional(session)]
    pub async fn runner_cancel_of(
        &self,
        organization_id: OrganizationId,
        run_id: RunId,
    ) -> Result<Option<TurnCancel>, CoreError> {
        let mut session_repository = session_repository;
        Ok(session_repository
            .of_run(run_id)
            .await?
            .filter(|session| session.organization_id == organization_id)
            .map(|session| TurnCancel {
                run_id: run_id.0,
                session_id: session.id.0,
                runner_id: session.runner_id,
            }))
    }
}

/// The agent may work on the repository: granted, or delegated to it by
/// the agents of the parent cards.
async fn granted(
    tx: &SharedTx<'_>,
    organization_id: OrganizationId,
    card: &Card,
    agent: &CrewAgent,
    target: &RepositoryTarget,
) -> Result<bool, CoreError> {
    if may_work_on(agent, &target.repository, card) {
        return Ok(true);
    }
    let parents = delegating_parents(tx, organization_id, card).await?;
    let chain: Vec<Delegator<'_>> = parents
        .iter()
        .map(|(card, agent)| Delegator { card, agent })
        .collect();
    Ok(delegated(&target.repository, card, &chain))
}

/// A turn to queue in a session.
pub(super) struct NewTurn {
    pub session: Session,
    pub card_id: CardId,
    pub agent_id: AgentId,
    pub repository: RepositoryRef,
    pub base_branch: String,
    pub initiated_by: String,
    pub allow_writes: bool,
    pub harness: RunnerHarness,
    /// The model asked for the run or the card; `None` leaves it to the CLI.
    pub model: Option<String>,
    pub role: TurnRole,
    /// The CLI session to resume; `None` for a new one.
    pub cli_session_id: Option<String>,
    pub prompt: String,
    pub instructions: Option<String>,
}

/// Queues a run as a turn of the session, and gives the message to send to
/// its runner. A reviewer never pushes.
#[allow(clippy::too_many_arguments)]
pub(super) async fn queue_turn(
    tx: &SharedTx<'_>,
    runs: &mut impl RunRepository,
    sessions: &mut impl SessionRepository,
    models: &mut impl ModelAssignmentRepository,
    emitter: &impl EventEmitter,
    turn: NewTurn,
    settings: &RunnerSettings,
    now: DateTime<Utc>,
) -> Result<QueuedTurn, CoreError> {
    let organization_id = turn.session.organization_id;
    let (mut run, queued) = Run::queue_execution(
        organization_id,
        turn.card_id,
        turn.repository.clone(),
        turn.base_branch.clone(),
        Vec::new(),
        turn.initiated_by.clone(),
        now,
    );
    run.models = models.get(organization_id).await?;
    runs.insert(&run).await?;
    sessions.attach_run(turn.session.id, run.id).await?;
    emitter.emit(&queued)?;
    PgAgentTaskRepository::new(tx)
        .insert(&AgentTask {
            run_id: run.id,
            organization_id,
            card_id: turn.card_id,
            agent_id: turn.agent_id,
            allow_writes: turn.allow_writes,
            model: None,
            created_by: turn.initiated_by,
            created_at: now,
        })
        .await?;
    Ok(QueuedTurn {
        run_id: run.id,
        turn: TurnStart {
            run_id: run.id.0,
            session_id: turn.session.id.0,
            runner_id: turn.session.runner_id.clone(),
            harness: turn.harness,
            model: turn.model,
            workspace: Workspace {
                repository: settings.clone_url(&turn.repository.to_string()),
                base_branch: turn.base_branch,
                branch: turn.session.branch.clone(),
            },
            cli_session_id: turn.cli_session_id,
            prompt: turn.prompt,
            instructions: turn.instructions,
            limits: Limits {
                deadline_secs: settings.deadline_secs,
            },
            push: settings.push && turn.role == TurnRole::Author,
            role: turn.role,
        },
    })
}

/// A turn of the loop failed without a report of its runner: the loop
/// waits for a person.
async fn stop_loop_of_failed_turn<S: SessionRepository>(
    sessions: &mut S,
    run_id: RunId,
    reason: &str,
    now: DateTime<Utc>,
) -> Result<(), CoreError> {
    let Some(session) = sessions.of_run(run_id).await? else {
        return Ok(());
    };
    let waiting = if sessions.review_of_run(run_id).await?.is_some() {
        sessions
            .finish_review(
                run_id,
                &ReviewOutcome {
                    head: None,
                    verdict: Err(reason.to_owned()),
                    finished_at: now,
                },
            )
            .await?;
        ReviewLoop::waiting(
            session.review.rounds,
            format!("relecture sans verdict : {reason}"),
        )
    } else if session.review.state == Some(ReviewState::Correcting) {
        ReviewLoop::waiting(
            session.review.rounds,
            format!("la correction a échoué : {reason}"),
        )
    } else {
        return Ok(());
    };
    sessions.set_review(session.id, &waiting).await
}

/// Locks the run when it is a turn of `session_id`, and gives its
/// organization.
async fn lock_turn_of<S: SessionRepository>(
    sessions: &mut S,
    run_id: RunId,
    session_id: uuid::Uuid,
) -> Result<Option<OrganizationId>, CoreError> {
    Ok(sessions
        .lock_turn(run_id)
        .await?
        .filter(|(_, session)| session.0 == session_id)
        .map(|(organization_id, _)| organization_id))
}

/// Appends a note of matos's own after the turn's last event: it comes
/// once the runner stopped reporting, so its `seq` is free.
async fn system_event(
    mut events: PgRunEventRepository<'_>,
    organization_id: OrganizationId,
    run_id: RunId,
    text: String,
) -> Result<Option<RunStreamNotice>, CoreError> {
    let seq = events.last_seq(run_id).await? + 1;
    if seq > EVENTS_MAX_PER_RUN {
        return Ok(None);
    }
    events
        .append(
            organization_id,
            run_id,
            &[SequencedRunEvent {
                seq,
                draft: RunEventDraft::System { text },
            }],
        )
        .await?;
    Ok(Some(RunStreamNotice::Events {
        run: run_id.0,
        org: organization_id.0,
        last: seq,
    }))
}

/// The comment an answered integration leaves on the card.
fn integrated_comment(
    integrated: &SessionIntegrated,
    branch: &str,
    target: &str,
    reason: Option<&str>,
) -> String {
    let mut text = match (integrated.ok, integrated.mode, &integrated.url) {
        (true, IntegrationMode::PullRequest, Some(url)) => {
            format!("Pull request de `{branch}` vers `{target}` : {url}")
        }
        (true, IntegrationMode::PullRequest, None) => {
            format!("Pull request de `{branch}` vers `{target}` ouverte.")
        }
        (true, IntegrationMode::Direct, _) => {
            let head = integrated.head.as_deref().unwrap_or_default();
            let short = head.get(..12).unwrap_or(head);
            format!("Branche `{branch}` intégrée dans `{target}` ({short}).")
        }
        (false, _, _) => format!("Intégration de `{branch}` dans `{target}` impossible."),
    };
    if let Some(reason) = reason {
        text.push_str(&format!("\n\n{reason}"));
    }
    text
}

/// The turn's prompt. A CLI without context gets the whole card; a resumed
/// one only what people wrote since the session's previous turn.
fn prompt_of(
    card: &Card,
    comments: &[CardComment],
    session: &Session,
    previous_turn: Option<DateTime<Utc>>,
) -> String {
    let human: Vec<CardComment> = comments
        .iter()
        .filter(|comment| comment.author.actor.is_none())
        .cloned()
        .collect();
    if session.starts_fresh() {
        return card_block(card, &human);
    }
    let since = previous_turn.unwrap_or(session.created_at);
    let fresh: Vec<&str> = human
        .iter()
        .filter(|comment| comment.created_at > since)
        .map(|comment| comment.body.trim())
        .filter(|body| !body.is_empty())
        .collect();
    if fresh.is_empty() {
        CONTINUE_PROMPT.to_owned()
    } else {
        fresh.join("\n\n")
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use matos_common::{AgentId, CardCommentId};

    use super::*;
    use crate::domain::{
        card::Author,
        runner::{RunnerHarness, RunnerId},
    };

    fn card() -> Card {
        let mut card = crate::domain::agent_task::delegated_access::tests::card(
            &[],
            crate::domain::card::Column::Todo,
        );
        card.title = "Implémente le parser".to_owned().try_into().unwrap();
        card
    }

    fn comment(card: &Card, body: &str, actor: Option<&str>, at: DateTime<Utc>) -> CardComment {
        CardComment {
            id: CardCommentId::new(),
            card_id: card.id,
            organization_id: card.organization_id,
            author: Author {
                subject: "user-1".into(),
                actor: actor.map(str::to_owned),
            },
            body: body.into(),
            created_at: at,
        }
    }

    fn session(card: &Card, cli: Option<&str>, created_at: DateTime<Utc>) -> Session {
        let mut session = Session::open(
            SessionOwner {
                organization_id: card.organization_id,
                card_id: card.id,
                agent_id: AgentId::new(),
            },
            RunnerId::try_from("poste".to_owned()).unwrap(),
            RunnerHarness::Claude,
            created_at,
        );
        session.cli_session_id = cli.map(str::to_owned);
        session
    }

    #[test]
    fn a_first_turn_carries_the_whole_card() {
        let card = card();
        let now = Utc::now();
        let prompt = prompt_of(&card, &[], &session(&card, None, now), None);
        assert!(prompt.contains("Title: Implémente le parser"));
    }

    #[test]
    fn a_later_turn_carries_only_the_human_replies_since_the_previous_turn() {
        let card = card();
        let now = Utc::now();
        let previous = now - Duration::minutes(5);
        let comments = [
            comment(&card, "ancienne", None, now - Duration::minutes(10)),
            comment(
                &card,
                "Fait.",
                Some("agent:dev"),
                now - Duration::minutes(2),
            ),
            comment(&card, "Ajoute des tests", None, now - Duration::minutes(1)),
        ];
        let session = session(&card, Some("cli-1"), now - Duration::hours(1));

        assert_eq!(
            prompt_of(&card, &comments, &session, Some(previous)),
            "Ajoute des tests"
        );
        assert_eq!(
            prompt_of(&card, &comments[..2], &session, Some(previous)),
            CONTINUE_PROMPT
        );
    }
}
