use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId, RoutineId, RoutineRunId, RoutineTriggerId};

use super::{
    Routine, RoutineListing, RoutineRun, RoutineRunView, Trigger,
    github::{GithubRoutineEvent, PendingReply, Settlement},
};
use crate::domain::source::TokenHash;

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait RoutineRepository: Send {
    fn insert(&mut self, routine: &Routine) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn update(&mut self, routine: &Routine) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn find(
        &mut self,
        organization_id: OrganizationId,
        id: RoutineId,
    ) -> impl Future<Output = Result<Option<RoutineListing>, CoreError>> + Send;

    /// By name; `archived` of `None` lists every routine.
    fn list(
        &mut self,
        organization_id: OrganizationId,
        archived: Option<bool>,
    ) -> impl Future<Output = Result<Vec<RoutineListing>, CoreError>> + Send;

    fn insert_trigger(
        &mut self,
        trigger: &Trigger,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn update_trigger(
        &mut self,
        trigger: &Trigger,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Whether a trigger was removed.
    fn delete_trigger(
        &mut self,
        organization_id: OrganizationId,
        routine_id: RoutineId,
        id: RoutineTriggerId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Across organizations: the token alone designates the trigger. Locks it.
    fn find_by_token(
        &mut self,
        hash: &TokenHash,
    ) -> impl Future<Output = Result<Option<(Routine, Trigger)>, CoreError>> + Send;

    /// Locks, skipping those another worker holds, up to `limit` enabled
    /// triggers of active routines that are due at `now` or hold a queued
    /// passage.
    fn claim_due(
        &mut self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<(Routine, Trigger)>, CoreError>> + Send;

    /// The enabled GitHub triggers of the organization's active routines,
    /// locked until the passages they start are recorded.
    fn github_triggers(
        &mut self,
        organization_id: OrganizationId,
    ) -> impl Future<Output = Result<Vec<(Routine, Trigger)>, CoreError>> + Send;

    fn mark_ran(
        &mut self,
        organization_id: OrganizationId,
        id: RoutineId,
        at: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait RoutineRunRepository: Send {
    fn insert(&mut self, run: &RoutineRun) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Saves the status, card, run and reason.
    fn save(&mut self, run: &RoutineRun) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn queued(
        &mut self,
        trigger_id: RoutineTriggerId,
    ) -> impl Future<Output = Result<Option<RoutineRun>, CoreError>> + Send;

    /// Passages a webhook or a GitHub event started.
    fn count_triggered_since(
        &mut self,
        trigger_id: RoutineTriggerId,
        since: DateTime<Utc>,
    ) -> impl Future<Output = Result<i64, CoreError>> + Send;

    /// Whether the routine's last card is neither done nor rejected.
    fn previous_card_open(
        &mut self,
        routine_id: RoutineId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Whether the routine's last card about this issue or pull request is
    /// neither done nor rejected.
    fn subject_card_open(
        &mut self,
        routine_id: RoutineId,
        subject: &str,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Newest first, with the total count.
    fn list(
        &mut self,
        organization_id: OrganizationId,
        routine_id: RoutineId,
        limit: i64,
        offset: i64,
    ) -> impl Future<Output = Result<(Vec<RoutineRunView>, i64), CoreError>> + Send;

    /// Locks, skipping those another worker holds, up to `limit` GitHub
    /// passages started after `not_before` whose trigger replies, whose run
    /// ended or never started, not replied yet, tried fewer than
    /// `REPLY_ATTEMPTS` times and not claimed since `stale_before`; marks them
    /// claimed at `now`.
    fn claim_replies(
        &mut self,
        now: DateTime<Utc>,
        stale_before: DateTime<Utc>,
        not_before: DateTime<Utc>,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<PendingReply>, CoreError>> + Send;

    /// Records the posted comment, or why it was not posted: a failure frees
    /// the passage for another attempt.
    fn settle_reply(
        &mut self,
        id: RoutineRunId,
        outcome: Result<DateTime<Utc>, String>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Fails the passages still `pending` since before `before`; returns how many.
    fn fail_stale(
        &mut self,
        before: DateTime<Utc>,
        reason: &str,
    ) -> impl Future<Output = Result<u64, CoreError>> + Send;
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait GithubRoutineEventRepository: Send {
    /// Queues a delivery; settled ones older than `forget_before` are dropped.
    fn enqueue(
        &mut self,
        event: &GithubRoutineEvent,
        forget_before: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Locks, skipping those another worker holds, up to `limit` pending
    /// deliveries never claimed or claimed before `stale_before`, and marks
    /// them claimed at `now`.
    fn claim(
        &mut self,
        now: DateTime<Utc>,
        stale_before: DateTime<Utc>,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<GithubRoutineEvent>, CoreError>> + Send;

    /// Records what became of a delivery and drops its payload.
    fn settle(
        &mut self,
        delivery_id: &str,
        settlement: &Settlement,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}
