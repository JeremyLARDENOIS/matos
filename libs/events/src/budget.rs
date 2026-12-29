use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{DomainEvent, Topic};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetAlerted {
    pub budget_id: Uuid,
    pub organization_id: Uuid,
    pub agent_id: Option<Uuid>,
    pub agent_name: Option<String>,
    pub level: i16,
    pub percent: i64,
    pub spent_micros: i64,
    pub limit_micros: i64,
    pub recipients: Vec<String>,
}

impl DomainEvent for BudgetAlerted {
    const KIND: &'static str = "budget.alerted";
    const TOPIC: Topic = Topic::Budgets;

    fn organization_id(&self) -> Uuid {
        self.organization_id
    }

    fn partition_key(&self) -> Uuid {
        self.budget_id
    }
}
