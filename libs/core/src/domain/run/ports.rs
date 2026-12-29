use chrono::{DateTime, Utc};
use matos_common::{CardId, CoreError, OrganizationId, RunId};

use super::{
    Run, RunFilter, RunOverview,
    checkpoint::{Checkpoint, CheckpointSummary, NewCheckpoint},
    event::{RunEvent, SequencedRunEvent},
    failover::StepKeys,
    step::Step,
    stream::RunStreamNotice,
};

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait RunRepository: Send {
    fn insert(&mut self, run: &Run) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Newest first, with the total count of the organization's runs.
    fn list(
        &mut self,
        organization_id: OrganizationId,
        filter: &RunFilter,
        limit: u32,
        offset: u32,
    ) -> impl Future<Output = Result<(Vec<RunOverview>, u64), CoreError>> + Send;

    fn find(
        &mut self,
        organization_id: OrganizationId,
        id: RunId,
    ) -> impl Future<Output = Result<Option<RunOverview>, CoreError>> + Send;

    /// The organization's queued and running runs, oldest first.
    fn list_active(
        &mut self,
        organization_id: OrganizationId,
        limit: u32,
    ) -> impl Future<Output = Result<Vec<RunOverview>, CoreError>> + Send;

    /// Locks the run for the calling worker; `None` if it does not exist or
    /// another worker holds it.
    fn lock(&mut self, id: RunId) -> impl Future<Output = Result<Option<Run>, CoreError>> + Send;

    /// Saves status, timestamps and trace id, and stamps the heartbeat that
    /// tells other workers the run is alive.
    fn save(
        &mut self,
        run: &Run,
        heartbeat_at: Option<DateTime<Utc>>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Runs waiting for a worker: queued ones, and running ones whose worker
    /// stopped beating before `stale_before`. Oldest first, all organizations.
    /// The turns of a session are a runner's, never a worker's.
    fn pending(
        &mut self,
        stale_before: DateTime<Utc>,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<RunId>, CoreError>> + Send;

    /// The executions of a card, newest first.
    fn list_for_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> impl Future<Output = Result<Vec<RunOverview>, CoreError>> + Send;

    fn has_active_execution(
        &mut self,
        card_id: CardId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    fn heartbeat_at(
        &mut self,
        id: RunId,
    ) -> impl Future<Output = Result<Option<DateTime<Utc>>, CoreError>> + Send;
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait StepRepository: Send {
    fn list(&mut self, run_id: RunId) -> impl Future<Output = Result<Vec<Step>, CoreError>> + Send;

    /// The steps of every given run, ordered by run then position.
    fn list_for_runs(
        &mut self,
        run_ids: &[RunId],
    ) -> impl Future<Output = Result<Vec<Step>, CoreError>> + Send;

    /// Inserts the step, or replaces the one at the same `(run_id, seq)`.
    fn save(&mut self, step: &Step) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn save_keys(
        &mut self,
        run_id: RunId,
        seq: i32,
        keys: &StepKeys,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn reopen(
        &mut self,
        run_id: RunId,
        seq: i32,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait RunEventRepository: Send {
    fn append(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        events: &[SequencedRunEvent],
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// The highest `seq` stored for the run; 0 when it has none.
    fn last_seq(&mut self, run_id: RunId) -> impl Future<Output = Result<i64, CoreError>> + Send;

    fn list_after(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        after_seq: i64,
        limit: u32,
    ) -> impl Future<Output = Result<Vec<RunEvent>, CoreError>> + Send;
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait CheckpointRepository: Send {
    /// Keeps the checkpoints of a run; one already stored under its number
    /// stays as it is, so a replayed log changes nothing.
    fn store(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        checkpoints: &[NewCheckpoint],
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn list(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
    ) -> impl Future<Output = Result<Vec<CheckpointSummary>, CoreError>> + Send;

    fn find(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        seq: i32,
    ) -> impl Future<Output = Result<Option<Checkpoint>, CoreError>> + Send;
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait RunStreamPublisher: Send + Sync {
    fn publish(
        &self,
        notice: &RunStreamNotice,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}
