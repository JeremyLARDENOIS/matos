use chrono::Utc;
use matos_common::{CoreError, ProjectId};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::domain::{
    audit::{AuditFilter, AuditPage, AuditSummary, service::AuditService},
    authorization::Subject,
    budget::{BudgetOverview, BudgetSettings, service::BudgetService},
    cost::{
        AgentSpend, CardFlow, CostFilter, CostReport, DaySpend, ModelSpend, Period, ProjectSpend,
        TaskSpend, UserSpend, service::CostService,
    },
};

impl MatosUseCase {
    #[transactional(audit, authz)]
    pub async fn list_audit_events(
        &self,
        subject: Subject,
        filter: AuditFilter,
    ) -> Result<AuditPage, CoreError> {
        AuditService::new(audit_repository, authz)
            .list(subject, filter)
            .await
    }

    #[transactional(audit, authz)]
    pub async fn audit_summary(
        &self,
        subject: Subject,
        period: Period,
    ) -> Result<AuditSummary, CoreError> {
        AuditService::new(audit_repository, authz)
            .summary(subject, period)
            .await
    }

    #[transactional(budget, authz)]
    pub async fn budgets(&self, subject: Subject) -> Result<BudgetOverview, CoreError> {
        BudgetService::new(budget_repository, authz)
            .overview(subject, Utc::now())
            .await
    }

    #[transactional(budget, authz)]
    pub async fn save_budgets(
        &self,
        subject: Subject,
        settings: BudgetSettings,
    ) -> Result<BudgetOverview, CoreError> {
        BudgetService::new(budget_repository, authz)
            .save(subject, settings, Utc::now())
            .await
    }

    #[transactional(cost, authz)]
    pub async fn project_costs(
        &self,
        subject: Subject,
        period: Period,
        filter: CostFilter,
    ) -> Result<CostReport<ProjectSpend>, CoreError> {
        CostService::new(cost_repository, authz)
            .projects(subject, period, filter)
            .await
    }

    #[transactional(cost, authz)]
    pub async fn agent_costs(
        &self,
        subject: Subject,
        period: Period,
        filter: CostFilter,
    ) -> Result<CostReport<AgentSpend>, CoreError> {
        CostService::new(cost_repository, authz)
            .agents(subject, period, filter)
            .await
    }

    #[transactional(cost, authz)]
    pub async fn task_costs(
        &self,
        subject: Subject,
        period: Period,
        project: Option<ProjectId>,
        filter: CostFilter,
    ) -> Result<CostReport<TaskSpend>, CoreError> {
        CostService::new(cost_repository, authz)
            .tasks(subject, period, project, filter)
            .await
    }

    #[transactional(cost, authz)]
    pub async fn user_costs(
        &self,
        subject: Subject,
        period: Period,
        filter: CostFilter,
    ) -> Result<CostReport<UserSpend>, CoreError> {
        CostService::new(cost_repository, authz)
            .users(subject, period, filter)
            .await
    }

    #[transactional(cost, authz)]
    pub async fn day_costs(
        &self,
        subject: Subject,
        period: Period,
        filter: CostFilter,
    ) -> Result<CostReport<DaySpend>, CoreError> {
        CostService::new(cost_repository, authz)
            .days(subject, period, filter)
            .await
    }

    #[transactional(cost, authz)]
    pub async fn model_costs(
        &self,
        subject: Subject,
        period: Period,
        filter: CostFilter,
    ) -> Result<CostReport<ModelSpend>, CoreError> {
        CostService::new(cost_repository, authz)
            .models(subject, period, filter)
            .await
    }

    #[transactional(cost, authz)]
    pub async fn card_flow(&self, subject: Subject, period: Period) -> Result<CardFlow, CoreError> {
        CostService::new(cost_repository, authz)
            .card_flow(subject, period)
            .await
    }
}
