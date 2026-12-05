use chrono::{DateTime, Utc};
use matos_common::{AgentId, CardId, CoreError, OrganizationId, RunId, SessionId};

use super::{
    IntegrationMode, Session, SessionStatus,
    review::{ReviewLoop, ReviewOutcome, SessionReview},
};

/// An integration asked of the session's runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationRequest {
    pub id: uuid::Uuid,
    pub at: DateTime<Utc>,
    pub mode: IntegrationMode,
    pub target: String,
}

/// The runner's answer to an integration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegrationOutcome {
    pub ok: bool,
    pub at: DateTime<Utc>,
    pub url: Option<String>,
    pub reason: Option<String>,
}

/// A turn the API gave up on: its runner never took it, or went silent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaleTurn {
    pub run_id: RunId,
    pub organization_id: OrganizationId,
    pub reason: String,
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait SessionRepository: Send {
    /// A second active session for the same card and agent is a conflict.
    fn insert(&mut self, session: &Session) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn find(
        &mut self,
        id: SessionId,
    ) -> impl Future<Output = Result<Option<Session>, CoreError>> + Send;

    fn find_active(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        agent_id: AgentId,
    ) -> impl Future<Output = Result<Option<Session>, CoreError>> + Send;

    /// The card's sessions, every agent and status, newest first.
    fn list_of_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> impl Future<Output = Result<Vec<Session>, CoreError>> + Send;

    /// Whether one of the session's turns is still queued or running.
    fn has_unfinished_turn(
        &mut self,
        id: SessionId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// The session a run is a turn of; `None` for the runs of other paths.
    fn of_run(
        &mut self,
        run_id: RunId,
    ) -> impl Future<Output = Result<Option<Session>, CoreError>> + Send;

    /// Makes the run a turn of the session.
    fn attach_run(
        &mut self,
        id: SessionId,
        run_id: RunId,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn record_cli_session(
        &mut self,
        id: SessionId,
        cli_session_id: &str,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn touch(
        &mut self,
        id: SessionId,
        at: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn set_status(
        &mut self,
        id: SessionId,
        status: SessionStatus,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Records an integration asked of the runner; it waits for its answer.
    fn request_integration(
        &mut self,
        id: SessionId,
        request: &IntegrationRequest,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Records the runner's answer to the integration `integration_id`;
    /// `false` when it is not the one waiting (a duplicate, or stale).
    fn finish_integration(
        &mut self,
        id: SessionId,
        integration_id: uuid::Uuid,
        outcome: &IntegrationOutcome,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// The session's latest turn; `None` before its first.
    fn latest_turn(
        &mut self,
        id: SessionId,
    ) -> impl Future<Output = Result<Option<RunId>, CoreError>> + Send;

    /// Locks a turn until the transaction ends, so its runner's reports and
    /// the liveness check change it one at a time. `None` when the run does
    /// not exist or is not a turn of a session.
    fn lock_turn(
        &mut self,
        run_id: RunId,
    ) -> impl Future<Output = Result<Option<(OrganizationId, SessionId)>, CoreError>> + Send;

    /// The session's latest author's turn, reviews left out.
    fn latest_author_turn(
        &mut self,
        id: SessionId,
    ) -> impl Future<Output = Result<Option<RunId>, CoreError>> + Send;

    /// Where the session's review loop stands now.
    fn set_review(
        &mut self,
        id: SessionId,
        review: &ReviewLoop,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Makes the run, a turn of the session, its review.
    fn insert_review(
        &mut self,
        review: &SessionReview,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// The review a run is; `None` for an author's turn.
    fn review_of_run(
        &mut self,
        run_id: RunId,
    ) -> impl Future<Output = Result<Option<SessionReview>, CoreError>> + Send;

    /// Records how a review ended; `false` when it already had.
    fn finish_review(
        &mut self,
        run_id: RunId,
        outcome: &ReviewOutcome,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// The session's latest review.
    fn latest_review(
        &mut self,
        id: SessionId,
    ) -> impl Future<Output = Result<Option<SessionReview>, CoreError>> + Send;

    /// When the session's latest author's turn was queued, reviews left
    /// out; `None` before its first.
    fn last_turn_queued_at(
        &mut self,
        id: SessionId,
    ) -> impl Future<Output = Result<Option<DateTime<Utc>>, CoreError>> + Send;

    /// Turns to fail: queued ones no runner took before `accept_before`, and
    /// running ones whose runner went silent before `now`.
    fn stale_turns(
        &mut self,
        accept_before: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<Vec<StaleTurn>, CoreError>> + Send;
}
