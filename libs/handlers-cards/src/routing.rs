use std::{borrow::Cow, sync::Arc};

use chrono::{DateTime, Utc};
use matos_common::AgentId;
use matos_core::domain::{
    budget::prices::PriceBook,
    routing::{CardRouting, FallbackCause},
};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use utoipa::ToSchema;
use uuid::Uuid;

const AUTO: &str = "auto";

pub struct TaskRouting<R> {
    pub router: Arc<R>,
    pub prices: Arc<PriceBook>,
}

impl<R> TaskRouting<R> {
    pub fn new(router: R, prices: PriceBook) -> Self {
        Self {
            router: Arc::new(router),
            prices: Arc::new(prices),
        }
    }
}

impl<R> Clone for TaskRouting<R> {
    fn clone(&self) -> Self {
        Self {
            router: Arc::clone(&self.router),
            prices: Arc::clone(&self.prices),
        }
    }
}

/// `assignee_agent_id` on a new card: an agent id, or `auto` for the Routeur.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentAssignee {
    Auto,
    Agent(AgentId),
}

impl<'de> Deserialize<'de> for AgentAssignee {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Cow::<'de, str>::deserialize(deserializer)?;
        if value == AUTO {
            return Ok(Self::Auto);
        }
        Uuid::parse_str(&value)
            .map(|id| Self::Agent(AgentId(id)))
            .map_err(|_| D::Error::custom("expected an agent id or \"auto\""))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FallbackCauseDto {
    NoRouter,
    NoCandidates,
    BudgetSpent,
    ProviderError,
    InvalidAnswer,
    NoMatch,
}

impl From<FallbackCause> for FallbackCauseDto {
    fn from(cause: FallbackCause) -> Self {
        match cause {
            FallbackCause::NoRouter => Self::NoRouter,
            FallbackCause::NoCandidates => Self::NoCandidates,
            FallbackCause::BudgetSpent => Self::BudgetSpent,
            FallbackCause::ProviderError => Self::ProviderError,
            FallbackCause::InvalidAnswer => Self::InvalidAnswer,
            FallbackCause::NoMatch => Self::NoMatch,
        }
    }
}

/// How a task sent with « Automatique » found its agent.
#[derive(Debug, Serialize, ToSchema)]
pub struct RoutingResponse {
    /// The agent routing chose: the Routeur's pick, or the Généraliste.
    pub agent_id: AgentId,
    /// The Routeur's reason, in French; null on a fallback.
    pub reason: Option<String>,
    /// Why the task went to the Généraliste; null when the Routeur chose.
    pub fallback: Option<FallbackCauseDto>,
    /// The Routeur's model; null when it was not called.
    pub router_model: Option<String>,
    pub cost_micros: i64,
    /// The agent the member picked instead with « Changer ».
    pub changed_to_agent_id: Option<AgentId>,
    pub changed_by: Option<String>,
    pub changed_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl From<&CardRouting> for RoutingResponse {
    fn from(routing: &CardRouting) -> Self {
        Self {
            agent_id: routing.agent_id,
            reason: routing.reason().map(str::to_owned),
            fallback: routing.fallback().map(Into::into),
            router_model: routing.router_model.clone(),
            cost_micros: routing.cost_micros,
            changed_to_agent_id: routing.change.as_ref().map(|change| change.agent_id),
            changed_by: routing
                .change
                .as_ref()
                .map(|change| change.changed_by.clone()),
            changed_at: routing.change.as_ref().map(|change| change.changed_at),
            created_at: routing.created_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn auto_or_an_agent_id_is_accepted_and_anything_else_refused() {
        assert_eq!(
            serde_json::from_value::<AgentAssignee>(json!("auto")).unwrap(),
            AgentAssignee::Auto
        );
        let id = Uuid::now_v7();
        assert_eq!(
            serde_json::from_value::<AgentAssignee>(json!(id)).unwrap(),
            AgentAssignee::Agent(AgentId(id))
        );
        for refused in [json!("Auto"), json!("rust"), json!(3)] {
            assert!(serde_json::from_value::<AgentAssignee>(refused).is_err());
        }
    }
}
