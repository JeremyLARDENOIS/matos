use chrono::{DateTime, Utc};
use matos_common::{AgentId, CardId, ConversationId, CoreError, OrganizationId, RunId};
use uuid::Uuid;

use super::{Budget, BudgetOverride, BudgetReservation, BudgetSettings, Spend};

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait BudgetRepository: Send {
    /// With the agents' names.
    fn list(
        &mut self,
        organization_id: OrganizationId,
    ) -> impl Future<Output = Result<Vec<Budget>, CoreError>> + Send;

    /// Replaces every budget of the organization.
    fn replace(
        &mut self,
        organization_id: OrganizationId,
        settings: &BudgetSettings,
        by: &str,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// How many of `agents` belong to the organization.
    fn count_agents(
        &mut self,
        organization_id: OrganizationId,
        agents: &[AgentId],
    ) -> impl Future<Output = Result<i64, CoreError>> + Send;

    fn count_members(
        &mut self,
        organization_id: OrganizationId,
        subjects: &[String],
    ) -> impl Future<Output = Result<i64, CoreError>> + Send;

    /// Every budget of every organization, for the periodic sweep.
    fn all(&mut self) -> impl Future<Output = Result<Vec<Budget>, CoreError>> + Send;

    fn find(
        &mut self,
        organization_id: OrganizationId,
        id: Uuid,
    ) -> impl Future<Output = Result<Option<Budget>, CoreError>> + Send;

    /// What the organization spent in the month starting at `month`: the cost
    /// of its steps plus its open reservations, agent task steps attributed
    /// to their agent.
    fn spend(
        &mut self,
        organization_id: OrganizationId,
        month: DateTime<Utc>,
    ) -> impl Future<Output = Result<Spend, CoreError>> + Send;

    /// What open reservations hold back in the month starting at `month`.
    fn reserved(
        &mut self,
        organization_id: OrganizationId,
        month: DateTime<Utc>,
    ) -> impl Future<Output = Result<i64, CoreError>> + Send;

    /// Inserts a reservation; the database decides whether it fits.
    fn reserve(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        seq: Option<i32>,
        estimate_micros: i64,
    ) -> impl Future<Output = Result<BudgetReservation, CoreError>> + Send;

    fn reserve_for_conversation(
        &mut self,
        organization_id: OrganizationId,
        conversation_id: ConversationId,
        estimate_micros: i64,
    ) -> impl Future<Output = Result<BudgetReservation, CoreError>> + Send;

    fn reserve_for_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        estimate_micros: i64,
    ) -> impl Future<Output = Result<BudgetReservation, CoreError>> + Send;

    fn settle(
        &mut self,
        id: Uuid,
        actual_micros: i64,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    fn release(
        &mut self,
        id: Uuid,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Releases what the step held; the number released.
    fn release_step(
        &mut self,
        run_id: RunId,
        seq: i32,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<u64, CoreError>> + Send;

    /// Releases everything the run held, refusals included.
    fn release_run(
        &mut self,
        run_id: RunId,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<u64, CoreError>> + Send;

    /// Releases the reservations older than `before` whose run is over, and
    /// those of a conversation, whatever happened to its turn.
    fn release_stale(
        &mut self,
        before: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<u64, CoreError>> + Send;

    fn has_refusal(
        &mut self,
        run_id: RunId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    fn grant(
        &mut self,
        grant: &BudgetOverride,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// The overrides still active at `at`, newest first.
    fn overrides(
        &mut self,
        organization_id: OrganizationId,
        at: DateTime<Utc>,
    ) -> impl Future<Output = Result<Vec<BudgetOverride>, CoreError>> + Send;

    /// Paused-for-budget runs the budget covers: the organization's budget
    /// covers all of its runs, an agent's only that agent's.
    fn paused_runs(
        &mut self,
        budget: &Budget,
    ) -> impl Future<Output = Result<Vec<RunId>, CoreError>> + Send;

    /// True the first time a level is recorded for the budget and month.
    fn record_alert(
        &mut self,
        budget_id: Uuid,
        month: DateTime<Utc>,
        level: i16,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Who manages the budget: who saved it and who granted overrides on it.
    fn managers(
        &mut self,
        budget_id: Uuid,
    ) -> impl Future<Output = Result<Vec<String>, CoreError>> + Send;
}
