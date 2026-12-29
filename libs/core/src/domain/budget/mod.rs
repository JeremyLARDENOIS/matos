pub mod ports;
pub mod prices;
pub mod reservation;
pub mod service;

pub use reservation::{
    BudgetOverride, BudgetReservation, PAUSE_REASON_BUDGET, ReservationStatus, estimate,
};

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Datelike, TimeZone, Utc};
use matos_common::{AgentId, CoreError, OrganizationId};
use uuid::Uuid;

pub const MAX_LIMIT_CENTS: i64 = 100_000_000_000;
pub const DEFAULT_ALERT_PERCENT: i16 = 80;
pub const MAX_AGENT_BUDGETS: usize = 200;
pub const MAX_MEMBER_BUDGETS: usize = 500;
const MICROS_PER_CENT: i128 = 10_000;

/// A monthly limit and when to warn before reaching it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    pub monthly_limit_cents: i64,
    pub alert_threshold_percent: i16,
}

impl Limit {
    pub fn new(
        monthly_limit_cents: i64,
        alert_threshold_percent: Option<i16>,
    ) -> Result<Self, CoreError> {
        if !(1..=MAX_LIMIT_CENTS).contains(&monthly_limit_cents) {
            return Err(CoreError::Invalid(format!(
                "a monthly limit is between 1 and {MAX_LIMIT_CENTS} cents"
            )));
        }
        let alert_threshold_percent = alert_threshold_percent.unwrap_or(DEFAULT_ALERT_PERCENT);
        if !(1..=100).contains(&alert_threshold_percent) {
            return Err(CoreError::Invalid(
                "the alert threshold is a percentage between 1 and 100".into(),
            ));
        }
        Ok(Self {
            monthly_limit_cents,
            alert_threshold_percent,
        })
    }
}

/// Every budget of an organization, as a whole: saving it replaces the previous set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BudgetSettings {
    pub organization: Option<Limit>,
    pub agents: Vec<(AgentId, Limit)>,
    pub members: Vec<(String, Limit)>,
}

impl BudgetSettings {
    pub fn new(
        organization: Option<Limit>,
        agents: Vec<(AgentId, Limit)>,
    ) -> Result<Self, CoreError> {
        if agents.len() > MAX_AGENT_BUDGETS {
            return Err(CoreError::Invalid(format!(
                "at most {MAX_AGENT_BUDGETS} agent budgets"
            )));
        }
        let mut seen = HashSet::new();
        if let Some((agent, _)) = agents.iter().find(|(agent, _)| !seen.insert(*agent)) {
            return Err(CoreError::Invalid(format!("agent {agent} has two budgets")));
        }
        Ok(Self {
            organization,
            agents,
            members: Vec::new(),
        })
    }

    pub fn with_members(mut self, members: Vec<(String, Limit)>) -> Result<Self, CoreError> {
        if members.len() > MAX_MEMBER_BUDGETS {
            return Err(CoreError::Invalid(format!(
                "at most {MAX_MEMBER_BUDGETS} member budgets"
            )));
        }
        let mut seen = HashSet::new();
        for (subject, _) in &members {
            if subject.trim().is_empty() || subject.chars().count() > 255 {
                return Err(CoreError::Invalid(
                    "a member budget names a member by a subject of 1 to 255 characters".into(),
                ));
            }
            if !seen.insert(subject.as_str()) {
                return Err(CoreError::Invalid(format!(
                    "member {subject} has two budgets"
                )));
            }
        }
        self.members = members;
        Ok(self)
    }

    pub fn member_subjects(&self) -> Vec<String> {
        self.members
            .iter()
            .map(|(subject, _)| subject.clone())
            .collect()
    }

    pub fn agent_ids(&self) -> Vec<AgentId> {
        self.agents.iter().map(|(agent, _)| *agent).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Budget {
    pub id: Uuid,
    pub organization_id: OrganizationId,
    /// `None` for the organization's own budget.
    pub agent_id: Option<AgentId>,
    pub agent_name: Option<String>,
    pub member_subject: Option<String>,
    pub member_name: Option<String>,
    pub limit: Limit,
    /// Cents the active overrides add to the limit until the end of the month.
    pub override_cents: i64,
    pub updated_by: String,
    pub updated_at: DateTime<Utc>,
}

impl Budget {
    pub fn is_organization(&self) -> bool {
        self.agent_id.is_none() && self.member_subject.is_none()
    }

    pub fn limit_micros(&self) -> i128 {
        (i128::from(self.limit.monthly_limit_cents) + i128::from(self.override_cents))
            * MICROS_PER_CENT
    }
}

/// What the organization spent over a window, in micro-dollars.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spend {
    pub total_micros: i64,
    pub by_agent: HashMap<AgentId, i64>,
    pub by_member: HashMap<String, i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetStatus {
    pub budget: Budget,
    pub spent_micros: i64,
    /// Share of the limit spent, rounded down; above 100 once exceeded.
    pub percent: i64,
    pub alert: bool,
    pub exceeded: bool,
}

impl BudgetStatus {
    pub fn of(budget: Budget, spend: &Spend) -> Self {
        let spent_micros = match (budget.agent_id, budget.member_subject.as_deref()) {
            (Some(agent), _) => spend.by_agent.get(&agent).copied().unwrap_or_default(),
            (None, Some(member)) => spend.by_member.get(member).copied().unwrap_or_default(),
            (None, None) => spend.total_micros,
        };
        let limit_micros = budget.limit_micros();
        let percent = i64::try_from(i128::from(spent_micros.max(0)) * 100 / limit_micros.max(1))
            .unwrap_or(i64::MAX);
        let exceeded = i128::from(spent_micros) > limit_micros;
        Self {
            alert: percent >= i64::from(budget.limit.alert_threshold_percent),
            exceeded,
            percent,
            spent_micros,
            budget,
        }
    }
}

impl BudgetStatus {
    pub fn is_spent(&self) -> bool {
        self.percent >= 100
    }
}

/// The budget that leaves nothing to start a run of `agent` with: the
/// organization's first, then the agent's own.
pub fn spent_budget(budgets: Vec<Budget>, spend: &Spend, agent: AgentId) -> Option<BudgetStatus> {
    let mut concerned: Vec<Budget> = budgets
        .into_iter()
        .filter(|budget| budget.member_subject.is_none())
        .filter(|budget| budget.agent_id.is_none_or(|id| id == agent))
        .collect();
    concerned.sort_by_key(|budget| budget.agent_id.is_some());
    concerned
        .into_iter()
        .map(|budget| BudgetStatus::of(budget, spend))
        .find(BudgetStatus::is_spent)
}

impl BudgetStatus {
    /// The levels, in percent, the budget has crossed: its alert threshold,
    /// then the whole limit.
    pub fn crossed_levels(&self) -> Vec<i16> {
        let threshold = self.budget.limit.alert_threshold_percent;
        let mut levels = Vec::new();
        if self.percent >= i64::from(threshold) {
            levels.push(threshold);
        }
        if self.percent >= 100 && threshold < 100 {
            levels.push(100);
        }
        levels
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetOverview {
    pub month_start: DateTime<Utc>,
    pub month_end: DateTime<Utc>,
    /// Spent by the whole organization this month, budgeted or not.
    pub spent_micros: i64,
    /// The organization's budget first, then the agents' by name.
    pub items: Vec<BudgetStatus>,
    /// What running calls hold back, already counted in `spent_micros`.
    pub reserved_micros: i64,
    /// The overrides that still raise a limit, newest first.
    pub overrides: Vec<BudgetOverride>,
}

/// The calendar month (UTC) `now` falls in, as `[start, end)`.
pub fn month_of(now: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    let first = |year: i32, month: u32| {
        Utc.with_ymd_and_hms(year, month, 1, 0, 0, 0)
            .single()
            .unwrap_or(now)
    };
    let start = first(now.year(), now.month());
    let end = if now.month() == 12 {
        first(now.year() + 1, 1)
    } else {
        first(now.year(), now.month() + 1)
    };
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget(agent_id: Option<AgentId>, cents: i64, alert: i16) -> Budget {
        Budget {
            id: Uuid::now_v7(),
            organization_id: OrganizationId::new(),
            agent_id,
            agent_name: None,
            member_subject: None,
            member_name: None,
            limit: Limit::new(cents, Some(alert)).unwrap(),
            override_cents: 0,
            updated_by: "user-1".into(),
            updated_at: Utc::now(),
        }
    }

    #[test]
    fn limits_and_thresholds_are_bounded() {
        assert!(Limit::new(0, None).is_err());
        assert!(Limit::new(MAX_LIMIT_CENTS + 1, None).is_err());
        assert!(Limit::new(100, Some(0)).is_err());
        assert!(Limit::new(100, Some(101)).is_err());
        assert_eq!(
            Limit::new(100, None).unwrap().alert_threshold_percent,
            DEFAULT_ALERT_PERCENT
        );
    }

    #[test]
    fn an_agent_has_one_budget_at_most() {
        let agent = AgentId::new();
        let limit = Limit::new(100, None).unwrap();
        assert!(BudgetSettings::new(None, vec![(agent, limit), (agent, limit)]).is_err());
        assert!(BudgetSettings::new(None, vec![(agent, limit)]).is_ok());
    }

    #[test]
    fn the_status_compares_the_spend_to_the_limit() {
        let agent = AgentId::new();
        let spend = Spend {
            total_micros: 3_000_000,
            by_agent: HashMap::from([(agent, 4_500_000)]),
            by_member: HashMap::new(),
        };
        let organization = BudgetStatus::of(budget(None, 400, 80), &spend);
        assert_eq!(organization.spent_micros, 3_000_000);
        assert_eq!(organization.percent, 75);
        assert!(!organization.alert);
        assert!(!organization.exceeded);
        let agent_status = BudgetStatus::of(budget(Some(agent), 400, 80), &spend);
        assert_eq!(agent_status.percent, 112);
        assert!(agent_status.alert);
        assert!(agent_status.exceeded);
        let idle = BudgetStatus::of(budget(Some(AgentId::new()), 400, 80), &spend);
        assert_eq!(idle.spent_micros, 0);
        assert_eq!(idle.percent, 0);
    }

    #[test]
    fn an_override_raises_the_limit_the_status_compares_to() {
        let spend = Spend {
            total_micros: 4_000_000,
            by_agent: HashMap::new(),
            by_member: HashMap::new(),
        };
        let mut raised = budget(None, 400, 80);
        assert!(BudgetStatus::of(raised.clone(), &spend).is_spent());
        raised.override_cents = 100;
        let status = BudgetStatus::of(raised, &spend);
        assert_eq!(status.percent, 80);
        assert!(!status.is_spent());
        assert!(!status.exceeded);
    }

    #[test]
    fn a_budget_is_spent_once_the_limit_is_reached() {
        let agent = AgentId::new();
        let other = AgentId::new();
        let spend = Spend {
            total_micros: 3_000_000,
            by_agent: HashMap::from([(agent, 2_000_000)]),
            by_member: HashMap::new(),
        };
        let budgets = |organization: i64, own: i64| {
            vec![
                budget(Some(agent), own, 80),
                budget(None, organization, 80),
                budget(Some(other), 1, 80),
            ]
        };

        assert_eq!(spent_budget(budgets(301, 201), &spend, agent), None);
        assert_eq!(
            spent_budget(budgets(301, 200), &spend, agent).map(|status| status.budget.agent_id),
            Some(Some(agent))
        );
        assert_eq!(
            spent_budget(budgets(300, 200), &spend, agent).map(|status| status.budget.agent_id),
            Some(None)
        );
        assert_eq!(spent_budget(vec![], &spend, agent), None);
    }

    #[test]
    fn a_budget_crosses_its_threshold_then_its_limit() {
        let at = |percent_micros: i64| {
            let spend = Spend {
                total_micros: percent_micros,
                by_agent: HashMap::new(),
                by_member: HashMap::new(),
            };
            BudgetStatus::of(budget(None, 100, 80), &spend).crossed_levels()
        };
        assert_eq!(at(790_000), Vec::<i16>::new());
        assert_eq!(at(800_000), vec![80]);
        assert_eq!(at(1_000_000), vec![80, 100]);
        let spend = Spend {
            total_micros: 1_000_000,
            by_agent: HashMap::new(),
            by_member: HashMap::new(),
        };
        assert_eq!(
            BudgetStatus::of(budget(None, 100, 100), &spend).crossed_levels(),
            vec![100]
        );
    }

    #[test]
    fn a_member_budget_compares_that_members_spend_to_its_limit() {
        let spend = Spend {
            total_micros: 9_000_000,
            by_agent: HashMap::new(),
            by_member: HashMap::from([("alice".to_owned(), 2_000_000)]),
        };
        let mut alice = budget(None, 400, 80);
        alice.member_subject = Some("alice".into());
        let status = BudgetStatus::of(alice.clone(), &spend);
        assert_eq!(status.spent_micros, 2_000_000);
        assert_eq!(status.percent, 50);
        assert!(!alice.is_organization());
        let mut bob = alice;
        bob.member_subject = Some("bob".into());
        assert_eq!(BudgetStatus::of(bob, &spend).spent_micros, 0);
    }

    #[test]
    fn a_member_budget_never_stops_the_launch_of_an_agent_run() {
        let agent = AgentId::new();
        let spend = Spend {
            total_micros: 0,
            by_agent: HashMap::new(),
            by_member: HashMap::from([("alice".to_owned(), 9_000_000)]),
        };
        let mut alice = budget(None, 100, 80);
        alice.member_subject = Some("alice".into());
        assert_eq!(spent_budget(vec![alice], &spend, agent), None);
    }

    #[test]
    fn a_member_has_one_budget_at_most() {
        let limit = Limit::new(100, None).unwrap();
        let settings = BudgetSettings::new(None, vec![]).unwrap();
        assert!(
            settings
                .clone()
                .with_members(vec![("alice".into(), limit), ("alice".into(), limit)])
                .is_err()
        );
        assert!(
            settings
                .clone()
                .with_members(vec![("  ".into(), limit)])
                .is_err()
        );
        let kept = settings
            .with_members(vec![("alice".into(), limit), ("bob".into(), limit)])
            .unwrap();
        assert_eq!(kept.member_subjects(), ["alice", "bob"]);
    }

    #[test]
    fn the_month_runs_from_the_first_to_the_next_first() {
        let now = Utc.with_ymd_and_hms(2026, 12, 18, 10, 0, 0).unwrap();
        let (start, end) = month_of(now);
        assert_eq!(start, Utc.with_ymd_and_hms(2026, 12, 1, 0, 0, 0).unwrap());
        assert_eq!(end, Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap());
        let (start, end) = month_of(Utc.with_ymd_and_hms(2026, 2, 1, 0, 0, 0).unwrap());
        assert_eq!(start, Utc.with_ymd_and_hms(2026, 2, 1, 0, 0, 0).unwrap());
        assert_eq!(end, Utc.with_ymd_and_hms(2026, 3, 1, 0, 0, 0).unwrap());
    }
}
