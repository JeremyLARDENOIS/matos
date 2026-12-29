use chrono::{DateTime, Duration, Utc};
use matos_common::{ConversationId, CoreError, OrganizationId, RunId};
use matos_events::{
    budget::BudgetAlerted,
    run::{RunPaused, RunResumed},
};
use matos_macros::transactional;
use uuid::Uuid;

use super::MatosUseCase;
use crate::domain::{
    authorization::Subject,
    budget::{
        Budget, BudgetOverride, BudgetReservation, BudgetStatus, PAUSE_REASON_BUDGET,
        ReservationStatus, month_of,
        ports::BudgetRepository,
        service::{BudgetService, GrantedOverride},
    },
    event::ports::EventEmitter,
    run::ports::RunRepository,
};

pub const STALE_RESERVATION_AFTER: Duration = Duration::hours(2);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BudgetSweep {
    pub released: u64,
    pub alerts: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverrideGranted {
    pub grant: BudgetOverride,
    pub resumed: Vec<RunId>,
}

async fn pause_running(
    runs: &mut impl RunRepository,
    budgets: &mut impl BudgetRepository,
    emitter: &impl EventEmitter,
    run_id: RunId,
    now: DateTime<Utc>,
) -> Result<bool, CoreError> {
    let Some(mut run) = runs.lock(run_id).await? else {
        return Ok(false);
    };
    if run.pause(PAUSE_REASON_BUDGET.to_owned()).is_err() {
        return Ok(false);
    }
    runs.save(&run, Some(now)).await?;
    budgets.release_run(run_id, now).await?;
    emitter.emit(&RunPaused {
        run_id: run_id.0,
        organization_id: run.organization_id.0,
        reason: PAUSE_REASON_BUDGET.to_owned(),
    })?;
    Ok(true)
}

impl MatosUseCase {
    /// Holds `estimate_micros` against the month's budgets for a call of the
    /// run, outside any step. The database decides: a call that does not fit
    /// is stored as refused and answered, never raised. This is what the
    /// egress proxy calls before it relays a request.
    pub async fn reserve_for_run(
        &self,
        run_id: RunId,
        organization_id: OrganizationId,
        estimate_micros: i64,
    ) -> Result<ReservationStatus, CoreError> {
        Ok(self
            .hold_for_run(run_id, organization_id, estimate_micros)
            .await?
            .status)
    }

    #[transactional(budget)]
    pub async fn hold_for_run(
        &self,
        run_id: RunId,
        organization_id: OrganizationId,
        estimate_micros: i64,
    ) -> Result<BudgetReservation, CoreError> {
        let mut budget_repository = budget_repository;
        budget_repository
            .reserve(organization_id, run_id, None, estimate_micros)
            .await
    }

    #[transactional(budget)]
    pub async fn reserve_for_conversation(
        &self,
        organization_id: OrganizationId,
        conversation_id: ConversationId,
        estimate_micros: i64,
    ) -> Result<BudgetReservation, CoreError> {
        let mut budget_repository = budget_repository;
        budget_repository
            .reserve_for_conversation(organization_id, conversation_id, estimate_micros)
            .await
    }

    #[transactional(budget)]
    pub async fn spent_organization_budget(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Option<BudgetStatus>, CoreError> {
        let mut budget_repository = budget_repository;
        let (month, _) = month_of(Utc::now());
        let spend = budget_repository.spend(organization_id, month).await?;
        Ok(budget_repository
            .list(organization_id)
            .await?
            .into_iter()
            .filter(Budget::is_organization)
            .map(|budget| BudgetStatus::of(budget, &spend))
            .find(BudgetStatus::is_spent))
    }

    /// The same hold for one call of a step; the step's end releases it.
    #[transactional(budget)]
    pub async fn reserve_for_step(
        &self,
        run_id: RunId,
        organization_id: OrganizationId,
        seq: i32,
        estimate_micros: i64,
    ) -> Result<BudgetReservation, CoreError> {
        let mut budget_repository = budget_repository;
        budget_repository
            .reserve(organization_id, run_id, Some(seq), estimate_micros)
            .await
    }

    #[transactional(budget)]
    pub async fn settle_reservation(
        &self,
        id: Uuid,
        actual_micros: i64,
    ) -> Result<bool, CoreError> {
        let mut budget_repository = budget_repository;
        budget_repository.settle(id, actual_micros).await
    }

    #[transactional(budget)]
    pub async fn release_reservation(&self, id: Uuid) -> Result<(), CoreError> {
        let mut budget_repository = budget_repository;
        budget_repository.release(id, Utc::now()).await
    }

    /// Releases everything the run holds, refusals included; the number released.
    #[transactional(budget)]
    pub async fn release_run_reservations(&self, run_id: RunId) -> Result<u64, CoreError> {
        let mut budget_repository = budget_repository;
        budget_repository.release_run(run_id, Utc::now()).await
    }

    #[transactional(budget)]
    pub async fn run_was_refused(&self, run_id: RunId) -> Result<bool, CoreError> {
        let mut budget_repository = budget_repository;
        budget_repository.has_refusal(run_id).await
    }

    /// Pauses a running run whose budget is spent and releases what it held.
    /// False when the run was not running, so a cancel is never overridden.
    #[transactional(run, budget, emitter)]
    pub async fn pause_run_for_budget(&self, run_id: RunId) -> Result<bool, CoreError> {
        let mut run_repository = run_repository;
        let mut budget_repository = budget_repository;
        pause_running(
            &mut run_repository,
            &mut budget_repository,
            emitter,
            run_id,
            Utc::now(),
        )
        .await
    }

    /// At the end of an execution: a run with a refused reservation goes
    /// `Paused` instead of finishing, and its reservations are released.
    #[transactional(run, budget, emitter)]
    pub async fn pause_run_if_refused(&self, run_id: RunId) -> Result<bool, CoreError> {
        let mut run_repository = run_repository;
        let mut budget_repository = budget_repository;
        if !budget_repository.has_refusal(run_id).await? {
            return Ok(false);
        }
        pause_running(
            &mut run_repository,
            &mut budget_repository,
            emitter,
            run_id,
            Utc::now(),
        )
        .await
    }

    /// Adds `extra_cents` to the budget until the end of the month and lets
    /// the runs it had paused go on.
    #[transactional(budget, run, emitter, authz)]
    pub async fn grant_budget_override(
        &self,
        subject: Subject,
        budget_id: Uuid,
        extra_cents: i64,
        reason: String,
    ) -> Result<OverrideGranted, CoreError> {
        let mut run_repository = run_repository;
        let now = Utc::now();
        let GrantedOverride { grant, resumable } = BudgetService::new(budget_repository, authz)
            .grant_override(subject, budget_id, extra_cents, &reason, now)
            .await?;
        let mut resumed = Vec::new();
        for run_id in resumable {
            let Some(mut run) = run_repository.lock(run_id).await? else {
                continue;
            };
            if run.resume().is_err() {
                continue;
            }
            run_repository.save(&run, Some(now)).await?;
            emitter.emit(&RunResumed {
                run_id: run_id.0,
                organization_id: run.organization_id.0,
            })?;
            resumed.push(run_id);
        }
        Ok(OverrideGranted { grant, resumed })
    }

    /// Releases the holds of runs that ended long ago and raises the alerts a
    /// budget earned: one per budget, month and level.
    #[transactional(budget, emitter)]
    pub async fn sweep_budgets(&self, now: DateTime<Utc>) -> Result<BudgetSweep, CoreError> {
        let mut budget_repository = budget_repository;
        let released = budget_repository
            .release_stale(now - STALE_RESERVATION_AFTER, now)
            .await?;
        let (month_start, _) = month_of(now);
        let mut alerts = 0;
        let mut organizations = Vec::new();
        let budgets = budget_repository.all().await?;
        for budget in &budgets {
            if !organizations.contains(&budget.organization_id) {
                organizations.push(budget.organization_id);
            }
        }
        for organization_id in organizations {
            let spend = budget_repository
                .spend(organization_id, month_start)
                .await?;
            for budget in budgets
                .iter()
                .filter(|budget| budget.organization_id == organization_id)
            {
                if budget.member_subject.is_some() {
                    continue;
                }
                let status = BudgetStatus::of(budget.clone(), &spend);
                for level in status.crossed_levels() {
                    if !budget_repository
                        .record_alert(budget.id, month_start, level)
                        .await?
                    {
                        continue;
                    }
                    emitter.emit(&BudgetAlerted {
                        budget_id: budget.id,
                        organization_id: organization_id.0,
                        agent_id: budget.agent_id.map(|agent| agent.0),
                        agent_name: budget.agent_name.clone(),
                        level,
                        percent: status.percent,
                        spent_micros: status.spent_micros,
                        limit_micros: i64::try_from(budget.limit_micros()).unwrap_or(i64::MAX),
                        recipients: budget_repository.managers(budget.id).await?,
                    })?;
                    alerts += 1;
                }
            }
        }
        Ok(BudgetSweep { released, alerts })
    }
}
