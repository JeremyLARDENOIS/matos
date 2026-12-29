use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId, RunId};
use uuid::Uuid;

use super::{
    Budget, BudgetOverride, BudgetOverview, BudgetSettings, BudgetStatus, month_of,
    ports::BudgetRepository,
};
use crate::domain::authorization::{
    AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require,
};

/// An override granted, and the paused runs it lets go on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantedOverride {
    pub grant: BudgetOverride,
    pub resumable: Vec<RunId>,
}

pub struct BudgetService<'a, R, A> {
    budgets: R,
    authorizer: &'a A,
}

impl<'a, R: BudgetRepository, A: Authorizer> BudgetService<'a, R, A> {
    pub fn new(budgets: R, authorizer: &'a A) -> Self {
        Self {
            budgets,
            authorizer,
        }
    }

    pub async fn overview(
        mut self,
        subject: Subject,
        now: DateTime<Utc>,
    ) -> Result<BudgetOverview, CoreError> {
        let organization_id = subject.organization_id;
        self.require(subject, Action::AuditRead).await?;
        self.assemble(organization_id, now).await
    }

    pub async fn save(
        mut self,
        subject: Subject,
        settings: BudgetSettings,
        now: DateTime<Utc>,
    ) -> Result<BudgetOverview, CoreError> {
        let organization_id = subject.organization_id;
        let by = subject.id.clone();
        self.require(subject, Action::BudgetManage).await?;
        let agents = settings.agent_ids();
        if !agents.is_empty() {
            let known = self.budgets.count_agents(organization_id, &agents).await?;
            if usize::try_from(known).unwrap_or_default() != agents.len() {
                return Err(CoreError::Invalid(
                    "a budget names an agent the organization does not have".into(),
                ));
            }
        }
        let members = settings.member_subjects();
        if !members.is_empty() {
            let known = self
                .budgets
                .count_members(organization_id, &members)
                .await?;
            if usize::try_from(known).unwrap_or_default() != members.len() {
                return Err(CoreError::Invalid(
                    "a budget names a member the organization does not have".into(),
                ));
            }
        }
        self.budgets
            .replace(organization_id, &settings, &by, now)
            .await?;
        self.assemble(organization_id, now).await
    }

    pub async fn grant_override(
        mut self,
        subject: Subject,
        budget_id: Uuid,
        extra_cents: i64,
        reason: &str,
        now: DateTime<Utc>,
    ) -> Result<GrantedOverride, CoreError> {
        let organization_id = subject.organization_id;
        let by = subject.id.clone();
        self.require(subject, Action::BudgetManage).await?;
        let budget = self
            .budgets
            .find(organization_id, budget_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        let grant = BudgetOverride::grant(budget_id, extra_cents, reason, by, now)?;
        self.budgets.grant(&grant).await?;
        let resumable = self.budgets.paused_runs(&budget).await?;
        Ok(GrantedOverride { grant, resumable })
    }

    async fn assemble(
        &mut self,
        organization_id: OrganizationId,
        now: DateTime<Utc>,
    ) -> Result<BudgetOverview, CoreError> {
        let (month_start, month_end) = month_of(now);
        let spend = self.budgets.spend(organization_id, month_start).await?;
        let reserved_micros = self.budgets.reserved(organization_id, month_start).await?;
        let overrides = self.budgets.overrides(organization_id, now).await?;
        let mut budgets = self.budgets.list(organization_id).await?;
        budgets.sort_by(|a, b| {
            let rank = |budget: &Budget| {
                (
                    budget.agent_id.is_some(),
                    budget.member_subject.is_some(),
                    budget
                        .agent_name
                        .clone()
                        .or_else(|| budget.member_name.clone())
                        .or_else(|| budget.member_subject.clone()),
                )
            };
            rank(a).cmp(&rank(b))
        });
        Ok(BudgetOverview {
            month_start,
            month_end,
            spent_micros: spend.total_micros,
            items: budgets
                .into_iter()
                .map(|budget| BudgetStatus::of(budget, &spend))
                .collect(),
            reserved_micros,
            overrides,
        })
    }

    async fn require(&self, subject: Subject, action: Action) -> Result<(), CoreError> {
        require(
            self.authorizer,
            AccessRequest::new(subject, action, ResourceKind::Budget, None),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use matos_common::{AgentId, OrganizationId, RunId};
    use uuid::Uuid;

    use super::*;
    use crate::domain::{
        authorization::{Decision, ports::MockAuthorizer},
        budget::{Limit, Spend, ports::MockBudgetRepository},
    };

    fn admin(organization_id: OrganizationId) -> Subject {
        Subject {
            id: "admin-1".into(),
            organization_id,
            actor: None,
            is_admin: true,
        }
    }

    fn allow() -> MockAuthorizer {
        let mut authorizer = MockAuthorizer::new();
        authorizer
            .expect_evaluate()
            .returning(|_| Box::pin(async { Ok(Decision::Allow) }));
        authorizer
    }

    #[tokio::test]
    async fn a_budget_on_a_foreign_agent_is_refused_before_anything_is_saved() {
        let mut repository = MockBudgetRepository::new();
        repository
            .expect_count_agents()
            .returning(|_, _| Box::pin(async { Ok(0) }));
        repository.expect_replace().never();
        let authorizer = allow();
        let settings =
            BudgetSettings::new(None, vec![(AgentId::new(), Limit::new(100, None).unwrap())])
                .unwrap();
        let error = BudgetService::new(repository, &authorizer)
            .save(admin(OrganizationId::new()), settings, Utc::now())
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Invalid(_)));
    }

    fn stored_budget(organization_id: OrganizationId, id: Uuid) -> crate::domain::budget::Budget {
        crate::domain::budget::Budget {
            id,
            organization_id,
            agent_id: None,
            agent_name: None,
            member_subject: None,
            member_name: None,
            limit: Limit::new(100, None).unwrap(),
            override_cents: 0,
            updated_by: "admin-1".into(),
            updated_at: Utc::now(),
        }
    }

    #[tokio::test]
    async fn a_budget_on_a_foreign_member_is_refused_before_anything_is_saved() {
        let mut repository = MockBudgetRepository::new();
        repository
            .expect_count_members()
            .returning(|_, _| Box::pin(async { Ok(0) }));
        repository.expect_replace().never();
        let authorizer = allow();
        let settings = BudgetSettings::new(None, vec![])
            .unwrap()
            .with_members(vec![("stranger".into(), Limit::new(100, None).unwrap())])
            .unwrap();
        let error = BudgetService::new(repository, &authorizer)
            .save(admin(OrganizationId::new()), settings, Utc::now())
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Invalid(_)));
    }

    #[tokio::test]
    async fn an_override_is_stored_and_names_the_runs_it_resumes() {
        let organization_id = OrganizationId::new();
        let budget_id = Uuid::now_v7();
        let paused = RunId::new();
        let mut repository = MockBudgetRepository::new();
        repository.expect_find().returning(move |_, _| {
            let budget = stored_budget(organization_id, budget_id);
            Box::pin(async move { Ok(Some(budget)) })
        });
        repository
            .expect_grant()
            .times(1)
            .withf(move |grant| {
                grant.budget_id == budget_id
                    && grant.extra_cents == 250
                    && grant.reason == "launch"
                    && grant.granted_by == "admin-1"
            })
            .returning(|_| Box::pin(async { Ok(()) }));
        repository
            .expect_paused_runs()
            .returning(move |_| Box::pin(async move { Ok(vec![paused]) }));
        let authorizer = allow();

        let granted = BudgetService::new(repository, &authorizer)
            .grant_override(
                admin(organization_id),
                budget_id,
                250,
                " launch ",
                Utc::now(),
            )
            .await
            .unwrap();

        assert_eq!(granted.resumable, [paused]);
        assert_eq!(granted.grant.extra_cents, 250);
    }

    #[tokio::test]
    async fn a_refused_manager_changes_nothing() {
        let mut repository = MockBudgetRepository::new();
        repository.expect_find().never();
        repository.expect_grant().never();
        let mut authorizer = MockAuthorizer::new();
        authorizer.expect_evaluate().returning(|_| {
            Box::pin(async {
                Ok(Decision::Deny {
                    reason: "not an admin".into(),
                })
            })
        });

        let error = BudgetService::new(repository, &authorizer)
            .grant_override(
                admin(OrganizationId::new()),
                Uuid::now_v7(),
                250,
                "launch",
                Utc::now(),
            )
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::Forbidden { .. }));
    }

    #[tokio::test]
    async fn saving_replaces_the_set_and_returns_the_month() {
        let mut repository = MockBudgetRepository::new();
        repository
            .expect_replace()
            .times(1)
            .withf(|_, settings, by, _| settings.organization.is_some() && by == "admin-1")
            .returning(|_, _, _, _| Box::pin(async { Ok(()) }));
        repository
            .expect_reserved()
            .returning(|_, _| Box::pin(async { Ok(0) }));
        repository
            .expect_overrides()
            .returning(|_, _| Box::pin(async { Ok(vec![]) }));
        repository.expect_spend().returning(|_, _| {
            Box::pin(async {
                Ok(Spend {
                    total_micros: 42,
                    ..Spend::default()
                })
            })
        });
        repository
            .expect_list()
            .returning(|_| Box::pin(async { Ok(vec![]) }));
        let authorizer = allow();
        let settings =
            BudgetSettings::new(Some(Limit::new(40_000, None).unwrap()), vec![]).unwrap();
        let overview = BudgetService::new(repository, &authorizer)
            .save(admin(OrganizationId::new()), settings, Utc::now())
            .await
            .unwrap();
        assert_eq!(overview.spent_micros, 42);
        assert!(overview.month_start < overview.month_end);
    }
}
