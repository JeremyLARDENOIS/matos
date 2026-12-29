//! The review loop on the runner path: a reviewer's turn after an author's
//! turn that committed, or on request, and the objections sent back to the
//! author. The decisions are the domain's (`session::review`); this queues
//! the turns they call for.

use chrono::{SubsecRound, Utc};
use matos_common::{CardId, CoreError, SessionId};
use matos_macros::transactional;
use matos_runner_protocol::TurnRole;

use super::{
    MatosUseCase,
    agent_run::{asked_model, assignee_autonomy},
    execute_pipeline::card_block,
    runner::{FinishedTurn, LoopStep, NewTurn, QueuedTurn, queue_turn},
};
use crate::domain::{
    authorization::{AccessRequest, Action, ResourceKind, Subject, require},
    card::{
        CardComment,
        ports::{CardCommentRepository, CardRepository},
    },
    crew::ports::CrewRepository,
    run::{RunSubject, ports::RunRepository},
    runner::{RunnerSettings, ports::RunnerRepository, runner_harness_of},
    session::{
        Session, SessionStatus,
        ports::SessionRepository,
        review::{
            ReviewLoop, ReviewState, Reviewer, SessionReview, Verdict, choose_reviewer,
            correction_prompt, review_prompt,
        },
    },
};

/// A review asked by hand, and the turn that runs it.
#[derive(Debug, Clone, PartialEq)]
pub struct RequestedReview {
    pub session: Session,
    pub queued: QueuedTurn,
}

/// Why a review was asked: the loop, or a person.
#[derive(Debug, Clone)]
enum Asked {
    Loop,
    Person(Subject),
}

impl MatosUseCase {
    /// Queues the loop's next turn once a turn ended, unless something else
    /// took the session meanwhile (a person's turn first of all). `None`
    /// when nothing is to be sent.
    pub async fn continue_review_loop(
        &self,
        done: &FinishedTurn,
        settings: &RunnerSettings,
    ) -> Result<Option<QueuedTurn>, CoreError> {
        match done.next {
            None => Ok(None),
            Some(LoopStep::Review(reviewer)) => {
                self.queue_review(done.session_id, reviewer, Asked::Loop, settings)
                    .await
            }
            Some(LoopStep::Correct) => self.queue_correction(done.session_id, settings).await,
        }
    }

    /// Asks another agent to review the session's committed work now. Whoever
    /// may start the card's agent may do it, once no turn of the session is
    /// going. With reviews on, its objections go back to the author as the
    /// loop's would, from a new cycle.
    pub async fn request_session_review(
        &self,
        subject: Subject,
        card_id: CardId,
        id: SessionId,
        settings: &RunnerSettings,
    ) -> Result<RequestedReview, CoreError> {
        let reviewer = self
            .review_allowed(subject.clone(), card_id, id, settings)
            .await?;
        let queued = self
            .queue_review(id, reviewer, Asked::Person(subject), settings)
            .await?
            .ok_or_else(|| {
                CoreError::Conflict(
                    "un tour de la session est en cours : attendez sa fin pour relire".into(),
                )
            })?;
        let session = self.session_of_run(queued.run_id).await?.ok_or_else(|| {
            CoreError::Internal(format!("the review {} has no session", queued.run_id))
        })?;
        Ok(RequestedReview { session, queued })
    }

    /// Checks a review asked by hand, and names its reviewer.
    #[transactional(card, session, runner, authz)]
    async fn review_allowed(
        &self,
        subject: Subject,
        card_id: CardId,
        id: SessionId,
        settings: &RunnerSettings,
    ) -> Result<Reviewer, CoreError> {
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
        let mut runner_repository = runner_repository;
        card_repository
            .find(organization_id, card_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        let session = session_repository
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
                "un tour de la session est en cours : attendez sa fin pour relire".into(),
            ));
        }
        if session_repository.latest_author_turn(id).await?.is_none() {
            return Err(CoreError::Conflict(
                "la session n'a pas encore travaillé : rien à relire".into(),
            ));
        }
        let announced = runner_repository
            .find(&session.runner_id)
            .await?
            .map(|runner| runner.harnesses)
            .unwrap_or_default();
        choose_reviewer(
            session.harness,
            &announced,
            settings.review.allow_same_harness,
        )
        .ok_or_else(|| {
            CoreError::Conflict(
                "aucun relecteur indépendant n'est disponible : l'autre CLI n'est pas connecté sur le runner de la session (RUNNER_REVIEW_ALLOW_SAME_HARNESS autorise le même CLI)".into(),
            )
        })
    }

    /// Queues a reviewer's turn in the session. `None` when the session
    /// cannot take it now: closed, or a turn is going.
    #[transactional(card, card_comment, run, session, model_assignment, emitter)]
    async fn queue_review(
        &self,
        id: SessionId,
        reviewer: Reviewer,
        asked: Asked,
        settings: &RunnerSettings,
    ) -> Result<Option<QueuedTurn>, CoreError> {
        let mut card_repository = card_repository;
        let mut card_comment_repository = card_comment_repository;
        let mut run_repository = run_repository;
        let mut session_repository = session_repository;
        let mut model_assignment_repository = model_assignment_repository;
        let Some(session) = session_repository.find(id).await? else {
            return Ok(None);
        };
        if session.status != SessionStatus::Active
            || session_repository.has_unfinished_turn(id).await?
            || run_repository.has_active_execution(session.card_id).await?
        {
            return Ok(None);
        }
        let Some(author_turn) = session_repository.latest_author_turn(id).await? else {
            return Ok(None);
        };
        let Some(author_run) = run_repository
            .find(session.organization_id, author_turn)
            .await?
            .map(|overview| overview.run)
        else {
            return Ok(None);
        };
        let RunSubject::Card {
            repository,
            base_branch,
            ..
        } = author_run.subject
        else {
            return Ok(None);
        };
        let Some(card) = card_repository
            .find(session.organization_id, session.card_id)
            .await?
        else {
            return Ok(None);
        };
        let human: Vec<CardComment> = card_comment_repository
            .list(session.organization_id, session.card_id)
            .await?
            .into_iter()
            .filter(|comment| comment.author.actor.is_none())
            .collect();
        let now = Utc::now().trunc_subsecs(6);
        let (automatic, initiated_by, rounds) = match asked {
            Asked::Loop => (true, author_run.initiated_by.clone(), session.review.rounds),
            // A person starts a new cycle.
            Asked::Person(subject) => (false, subject.id, 0),
        };
        let queued = queue_turn(
            &tx,
            &mut run_repository,
            &mut session_repository,
            &mut model_assignment_repository,
            emitter,
            NewTurn {
                session: session.clone(),
                card_id: session.card_id,
                agent_id: session.agent_id,
                repository,
                base_branch,
                initiated_by,
                allow_writes: false,
                harness: reviewer.harness,
                model: None,
                role: TurnRole::Reviewer,
                cli_session_id: None,
                prompt: review_prompt(&card_block(&card, &human)),
                instructions: None,
            },
            settings,
            now,
        )
        .await?;
        session_repository
            .insert_review(&SessionReview {
                run_id: queued.run_id,
                session_id: id,
                harness: reviewer.harness,
                reduced_independence: reviewer.reduced_independence,
                automatic,
                created_at: now,
                outcome: None,
            })
            .await?;
        session_repository
            .set_review(
                id,
                &ReviewLoop {
                    state: Some(ReviewState::Reviewing),
                    rounds,
                    reason: None,
                },
            )
            .await?;
        Ok(Some(queued))
    }

    /// Sends the latest review's objections to the author, in the author's
    /// CLI session. `None` when the loop no longer waits for it: a person's
    /// turn took the hand, or the session cannot take a turn now.
    #[transactional(card, crew_agent, run, session, model_assignment, emitter)]
    async fn queue_correction(
        &self,
        id: SessionId,
        settings: &RunnerSettings,
    ) -> Result<Option<QueuedTurn>, CoreError> {
        let mut card_repository = card_repository;
        let mut crew_agent_repository = crew_agent_repository;
        let mut run_repository = run_repository;
        let mut session_repository = session_repository;
        let mut model_assignment_repository = model_assignment_repository;
        let Some(session) = session_repository.find(id).await? else {
            return Ok(None);
        };
        if session.status != SessionStatus::Active
            || session.review.state != Some(ReviewState::Correcting)
            || session_repository.has_unfinished_turn(id).await?
            || run_repository.has_active_execution(session.card_id).await?
        {
            return Ok(None);
        }
        let review = session_repository.latest_review(id).await?;
        let Some((reviewer, Some(Ok(verdict)))) = review.map(|review| {
            (
                review.harness,
                review.outcome.map(|outcome| outcome.verdict),
            )
        }) else {
            return Ok(None);
        };
        if verdict.verdict != Verdict::ChangesRequested {
            return Ok(None);
        }
        let agent = crew_agent_repository
            .find(session.organization_id, session.agent_id)
            .await?
            .filter(|agent| !agent.archived && !agent.paused);
        let Some(agent) = agent else {
            session_repository
                .set_review(
                    id,
                    &ReviewLoop::waiting(
                        session.review.rounds,
                        "l'agent de la session est en pause ou archivé",
                    ),
                )
                .await?;
            return Ok(None);
        };
        let Some(author_turn) = session_repository.latest_author_turn(id).await? else {
            return Ok(None);
        };
        let Some(author_run) = run_repository
            .find(session.organization_id, author_turn)
            .await?
            .map(|overview| overview.run)
        else {
            return Ok(None);
        };
        let RunSubject::Card {
            repository,
            base_branch,
            ..
        } = author_run.subject
        else {
            return Ok(None);
        };
        let instructions = Some(agent.instructions.trim())
            .filter(|instructions| !instructions.is_empty())
            .map(str::to_owned);
        let model = card_repository
            .find(session.organization_id, session.card_id)
            .await?
            .as_ref()
            .and_then(|card| asked_model(None, card))
            .filter(|model| runner_harness_of(model) == Some(session.harness))
            .map(str::to_owned);
        let prompt = correction_prompt(
            reviewer,
            &verdict,
            session.review.rounds,
            settings.review.rounds,
        );
        let queued = queue_turn(
            &tx,
            &mut run_repository,
            &mut session_repository,
            &mut model_assignment_repository,
            emitter,
            NewTurn {
                harness: session.harness,
                cli_session_id: session.cli_session_id.clone(),
                card_id: session.card_id,
                agent_id: session.agent_id,
                session,
                repository,
                base_branch,
                initiated_by: author_run.initiated_by,
                allow_writes: false,
                model,
                role: TurnRole::Author,
                prompt,
                instructions,
            },
            settings,
            Utc::now().trunc_subsecs(6),
        )
        .await?;
        Ok(Some(queued))
    }
}
