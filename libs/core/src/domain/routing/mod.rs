pub mod ports;
pub mod service;

use chrono::{DateTime, Utc};
use matos_common::{AgentId, CardId, CoreError, OrganizationId};
use uuid::Uuid;

use crate::domain::{agent::Usage, crew::CrewAgent, execution::RepositoryRef};

pub const ROUTER_MAX_OUTPUT_TOKENS: u32 = 512;
pub const REASON_MAX_CHARS: usize = 300;
pub const TASK_MAX_CHARS: usize = 8_000;
pub const NO_MATCH: &str = "none";
pub const PROMPT_OVERHEAD_BYTES: usize = 2_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingCandidate {
    pub id: AgentId,
    pub name: String,
    pub role: String,
    pub description: String,
    pub skills: Vec<String>,
}

impl From<&CrewAgent> for RoutingCandidate {
    fn from(agent: &CrewAgent) -> Self {
        Self {
            id: agent.id,
            name: agent.name.clone(),
            role: agent.role.clone(),
            description: agent.description.clone(),
            skills: agent.skills.as_slice().to_vec(),
        }
    }
}

/// The specialized agents the caller could pick by hand for this task: not
/// archived and not paused. Those granted every repository the task names
/// come alone when there is one; the member's choice opens them to the others.
pub fn candidates(agents: &[CrewAgent], repositories: &[RepositoryRef]) -> Vec<RoutingCandidate> {
    let usable: Vec<&CrewAgent> = agents
        .iter()
        .filter(|agent| !agent.archived && !agent.paused && !agent.generalist)
        .collect();
    let granted: Vec<&CrewAgent> = usable
        .iter()
        .copied()
        .filter(|agent| {
            repositories
                .iter()
                .all(|repository| agent.repository_grants.allows(repository))
        })
        .collect();
    let listed = if granted.is_empty() { usable } else { granted };
    listed.into_iter().map(RoutingCandidate::from).collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingRequest {
    pub task: String,
    pub candidates: Vec<RoutingCandidate>,
}

impl RoutingRequest {
    pub fn new(task: &str, candidates: Vec<RoutingCandidate>) -> Self {
        Self {
            task: task.trim().chars().take(TASK_MAX_CHARS).collect(),
            candidates,
        }
    }

    pub fn size_bytes(&self) -> usize {
        self.task.len()
            + self
                .candidates
                .iter()
                .map(|candidate| {
                    candidate.name.len()
                        + candidate.role.len()
                        + candidate.description.len()
                        + candidate.skills.iter().map(String::len).sum::<usize>()
                })
                .sum::<usize>()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouterAnswer {
    pub agent_id: String,
    pub reason: String,
    pub usage: Usage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackCause {
    NoRouter,
    NoCandidates,
    BudgetSpent,
    ProviderError,
    InvalidAnswer,
    NoMatch,
}

impl FallbackCause {
    pub const ALL: [FallbackCause; 6] = [
        Self::NoRouter,
        Self::NoCandidates,
        Self::BudgetSpent,
        Self::ProviderError,
        Self::InvalidAnswer,
        Self::NoMatch,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoRouter => "no_router",
            Self::NoCandidates => "no_candidates",
            Self::BudgetSpent => "budget_spent",
            Self::ProviderError => "provider_error",
            Self::InvalidAnswer => "invalid_answer",
            Self::NoMatch => "no_match",
        }
    }
}

impl TryFrom<&str> for FallbackCause {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|cause| cause.as_str() == value)
            .ok_or_else(|| CoreError::Internal(format!("unknown fallback cause {value}")))
    }
}

/// An agent the Routeur chose among the candidates. Built only from an answer
/// that names one of them, so an agent outside the list never gets a task.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct RoutedAgent {
    agent_id: AgentId,
    reason: String,
}

impl RoutedAgent {
    pub fn agent_id(&self) -> AgentId {
        self.agent_id
    }

    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl TryFrom<(&[RoutingCandidate], &RouterAnswer)> for RoutedAgent {
    type Error = FallbackCause;

    fn try_from(
        (candidates, answer): (&[RoutingCandidate], &RouterAnswer),
    ) -> Result<Self, Self::Error> {
        let named = answer.agent_id.trim();
        if named.eq_ignore_ascii_case(NO_MATCH) {
            return Err(FallbackCause::NoMatch);
        }
        let agent_id = Uuid::parse_str(named)
            .map(AgentId)
            .map_err(|_| FallbackCause::InvalidAnswer)?;
        if !candidates.iter().any(|candidate| candidate.id == agent_id) {
            return Err(FallbackCause::InvalidAnswer);
        }
        Ok(Self {
            agent_id,
            reason: answer
                .reason
                .trim()
                .chars()
                .take(REASON_MAX_CHARS)
                .collect(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoutingDecision {
    Routed { reason: String },
    Fallback(FallbackCause),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutingChange {
    pub agent_id: AgentId,
    pub changed_by: String,
    pub changed_at: DateTime<Utc>,
}

/// The trace of one routing: where the task went, why, and what it cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardRouting {
    pub id: Uuid,
    pub organization_id: OrganizationId,
    pub card_id: CardId,
    pub routed_by: String,
    pub agent_id: AgentId,
    pub decision: RoutingDecision,
    pub router_model: Option<String>,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub cost_micros: i64,
    pub change: Option<RoutingChange>,
    pub created_at: DateTime<Utc>,
}

impl CardRouting {
    pub fn reason(&self) -> Option<&str> {
        match &self.decision {
            RoutingDecision::Routed { reason } => Some(reason),
            RoutingDecision::Fallback(_) => None,
        }
    }

    pub fn fallback(&self) -> Option<FallbackCause> {
        match self.decision {
            RoutingDecision::Routed { .. } => None,
            RoutingDecision::Fallback(cause) => Some(cause),
        }
    }

    /// The agent the card is with now: the member's choice once they changed it.
    pub fn current_agent(&self) -> AgentId {
        self.change
            .as_ref()
            .map_or(self.agent_id, |change| change.agent_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(name: &str) -> RoutingCandidate {
        RoutingCandidate {
            id: AgentId(Uuid::now_v7()),
            name: name.into(),
            role: String::new(),
            description: String::new(),
            skills: Vec::new(),
        }
    }

    fn answer(agent_id: &str, reason: &str) -> RouterAnswer {
        RouterAnswer {
            agent_id: agent_id.into(),
            reason: reason.into(),
            usage: Usage {
                model: "m".into(),
                input_tokens: 1,
                output_tokens: 1,
                ..Default::default()
            },
        }
    }

    #[test]
    fn an_answer_naming_a_candidate_is_routed_with_its_reason() {
        let candidates = [candidate("Rust"), candidate("DevOps")];
        let id = candidates[0].id;
        let routed = RoutedAgent::try_from((
            &candidates[..],
            &answer(&format!(" {} ", id.0), "  Allocations du parser. "),
        ))
        .unwrap();
        assert_eq!(routed.agent_id(), id);
        assert_eq!(routed.reason(), "Allocations du parser.");
    }

    #[test]
    fn an_unknown_or_malformed_id_is_an_invalid_answer() {
        let candidates = [candidate("Rust")];
        for named in [Uuid::now_v7().to_string(), "Rust".into(), String::new()] {
            assert_eq!(
                RoutedAgent::try_from((&candidates[..], &answer(&named, "r"))),
                Err(FallbackCause::InvalidAnswer),
                "{named}"
            );
        }
    }

    #[test]
    fn none_means_no_agent_fits() {
        let candidates = [candidate("Rust")];
        assert_eq!(
            RoutedAgent::try_from((&candidates[..], &answer("None", "r"))),
            Err(FallbackCause::NoMatch)
        );
    }

    #[test]
    fn a_long_reason_is_cut() {
        let candidates = [candidate("Rust")];
        let routed = RoutedAgent::try_from((
            &candidates[..],
            &answer(&candidates[0].id.0.to_string(), &"a".repeat(1000)),
        ))
        .unwrap();
        assert_eq!(routed.reason().chars().count(), REASON_MAX_CHARS);
    }

    fn crew(slug: &str, grants: &[&str]) -> CrewAgent {
        let mut agent = crate::domain::crew::tests::agent(OrganizationId::new(), slug);
        agent.id = AgentId::new();
        agent.repository_grants = crate::domain::crew::RepositoryGrants::try_from(
            grants.iter().map(|g| (*g).to_owned()).collect::<Vec<_>>(),
        )
        .unwrap();
        agent
    }

    #[test]
    fn an_archived_paused_unknown_or_ungranted_agent_falls_back_to_the_generalist() {
        let usable = crew("rust", &["acme/parser"]);
        let mut archived = crew("archive", &["acme/parser"]);
        archived.archived = true;
        let mut paused = crew("pause", &["acme/parser"]);
        paused.paused = true;
        let ungranted = crew("devops", &["acme/infra"]);
        let mut generalist = crew("generaliste", &["acme/parser"]);
        generalist.generalist = true;
        let agents = [
            usable.clone(),
            archived.clone(),
            paused.clone(),
            ungranted.clone(),
            generalist.clone(),
        ];
        let listed = candidates(&agents, &["acme/parser".parse().unwrap()]);
        assert_eq!(listed.iter().map(|c| c.id).collect::<Vec<_>>(), [usable.id]);
        for refused in [
            archived.id,
            paused.id,
            ungranted.id,
            generalist.id,
            AgentId::new(),
        ] {
            assert_eq!(
                RoutedAgent::try_from((&listed[..], &answer(&refused.0.to_string(), "r"))),
                Err(FallbackCause::InvalidAnswer),
                "{refused:?}"
            );
        }
        assert!(
            RoutedAgent::try_from((&listed[..], &answer(&usable.id.0.to_string(), "r"))).is_ok()
        );
    }

    #[test]
    fn a_repository_nobody_is_granted_leaves_every_usable_specialist() {
        let mut paused = crew("pause", &[]);
        paused.paused = true;
        let agents = [crew("rust", &["acme/parser"]), crew("docs", &[]), paused];
        let listed = candidates(&agents, &["acme/web".parse().unwrap()]);
        assert_eq!(listed.len(), 2);
    }

    #[test]
    fn without_a_repository_every_usable_specialist_is_a_candidate() {
        let agents = [crew("rust", &["acme/parser"]), crew("docs", &[])];
        assert_eq!(candidates(&agents, &[]).len(), 2);
    }

    #[test]
    fn every_fallback_cause_reads_back() {
        for cause in FallbackCause::ALL {
            assert_eq!(FallbackCause::try_from(cause.as_str()).unwrap(), cause);
        }
        assert!(FallbackCause::try_from("other").is_err());
    }
}
