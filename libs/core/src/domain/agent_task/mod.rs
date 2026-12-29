pub mod delegated_access;
pub mod model_choice;
pub mod ports;
pub mod run_model;
pub mod subtask;
pub mod tools;

use std::time::Duration;

use chrono::{DateTime, Utc};
use matos_common::{AgentId, CardId, CoreError, OrganizationId, RunId};

use self::model_choice::ChoiceRefusal;
use crate::domain::{
    conversation::turn::TurnLimits,
    execution::{RepositoryRef, valid_branch_name},
    provider::ModelRef,
};

pub const AGENT_ACTOR_PREFIX: &str = "agent:";
pub const AGENT_TASK_MAX_TOOL_CALLS: usize = 30;
pub const AGENT_TASK_MAX_OUTPUT_TOKENS: u32 = 16_000;
pub const AGENT_TASK_DEADLINE: Duration = Duration::from_secs(10 * 60);

pub fn agent_task_limits() -> TurnLimits {
    TurnLimits {
        max_tool_calls: AGENT_TASK_MAX_TOOL_CALLS,
        max_output_tokens: AGENT_TASK_MAX_OUTPUT_TOKENS,
    }
}

pub fn actor_of(slug: &str) -> String {
    format!("{AGENT_ACTOR_PREFIX}{slug}")
}

pub fn is_agent_actor(actor: &str) -> bool {
    actor.starts_with(AGENT_ACTOR_PREFIX)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTask {
    pub run_id: RunId,
    pub organization_id: OrganizationId,
    pub card_id: CardId,
    pub agent_id: AgentId,
    pub allow_writes: bool,
    /// The provider and model the run resolved to, kept so a resumed run
    /// keeps them. Never the key.
    pub model: Option<ModelRef>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartAgentRun {
    pub expected_version: i32,
    pub allow_writes: bool,
    /// The model of this run only, in place of the agent's.
    pub model: Option<String>,
}

/// The repository an agent run works on through the executor, instead of
/// its MCP connectors.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryTarget {
    pub repository: RepositoryRef,
    /// `None` until the code host told the default branch.
    pub base_branch: Option<String>,
    pub extra_repositories: ExtraRepositories,
}

pub const MAX_EXTRA_REPOSITORIES: usize = 4;

/// The repositories a change run modifies besides its primary one: at most
/// `MAX_EXTRA_REPOSITORIES`, distinct, and never the primary.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtraRepositories(Vec<RepositoryRef>);

impl ExtraRepositories {
    pub fn new(
        primary: &RepositoryRef,
        repositories: Vec<RepositoryRef>,
    ) -> Result<Self, AgentRunRefusal> {
        let same = |a: &RepositoryRef, b: &RepositoryRef| {
            a.owner().eq_ignore_ascii_case(b.owner()) && a.name().eq_ignore_ascii_case(b.name())
        };
        let distinct = repositories.iter().enumerate().all(|(index, repository)| {
            !same(repository, primary)
                && repositories[..index]
                    .iter()
                    .all(|earlier| !same(earlier, repository))
        });
        if repositories.len() > MAX_EXTRA_REPOSITORIES || !distinct {
            return Err(AgentRunRefusal::TooManyRepositories);
        }
        Ok(Self(repositories))
    }

    pub fn as_slice(&self) -> &[RepositoryRef] {
        &self.0
    }

    pub fn into_vec(self) -> Vec<RepositoryRef> {
        self.0
    }
}

impl RepositoryTarget {
    pub fn new(repository: RepositoryRef, base_branch: Option<String>) -> Result<Self, CoreError> {
        let base_branch = base_branch
            .map(|branch| branch.trim().to_owned())
            .filter(|branch| !branch.is_empty());
        if let Some(branch) = &base_branch
            && !valid_branch_name(branch)
        {
            return Err(CoreError::Invalid(format!(
                "base_branch is not a valid branch name: {branch:?}"
            )));
        }
        Ok(Self {
            repository,
            base_branch,
            extra_repositories: ExtraRepositories::default(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgentRunRefusal {
    #[error("the card is not assigned to an agent")]
    NoAssignee,
    #[error("the assigned agent is archived")]
    AgentArchived,
    #[error("the assigned agent is paused: resume it before running it")]
    AgentPaused,
    #[error("connector {0} is not connected")]
    NotConnected(String),
    #[error("{}", crate::domain::user_provider::NO_PROVIDER_MESSAGE)]
    NoProvider,
    #[error("the agent has no access to repository {0}")]
    RepositoryNotGranted(String),
    #[error("GitHub is not connected for this organization")]
    GithubNotConnected,
    #[error("repository runs are disabled: {0}")]
    ExecutorDisabled(String),
    #[error("at most 4 extra repositories, distinct from the main repository and from each other")]
    TooManyRepositories,
    #[error("the agent's FerrisKey identity is not active yet: retry in a minute")]
    IdentityNotActive,
    /// No runner can take the turn; the message says why.
    #[error("{0}")]
    NoRunner(String),
    #[error("no runner drives the CLI of model {0} yet: choose a Claude or Codex model")]
    HarnessNotSupported(String),
    #[error("the monthly budget of {0} is spent")]
    BudgetSpent(String),
    #[error("the agent is capped to read-only: no writes, even approved")]
    AgentReadOnly,
    #[error("model {0:?} is not served by a harness with a connected provider")]
    ModelNotAvailable(String),
    #[error(transparent)]
    ProviderNotUsable(#[from] ChoiceRefusal),
}

impl AgentRunRefusal {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoAssignee => "card_without_agent",
            Self::AgentArchived => "agent_archived",
            Self::AgentPaused => "agent_paused",
            Self::NotConnected(_) => "not_connected",
            Self::NoProvider => "no_provider",
            Self::RepositoryNotGranted(_) => "repository_not_granted",
            Self::GithubNotConnected => "github_not_connected",
            Self::ExecutorDisabled(_) => "executor_disabled",
            Self::TooManyRepositories => "too_many_repositories",
            Self::IdentityNotActive => "agent_identity_not_active",
            Self::NoRunner(_) => "no_runner",
            Self::HarnessNotSupported(_) => "harness_not_supported",
            Self::BudgetSpent(_) => "budget_spent",
            Self::AgentReadOnly => "agent_read_only",
            Self::ModelNotAvailable(_) => "model_not_available",
            Self::ProviderNotUsable(_) => "provider_not_usable",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AgentRunError {
    #[error(transparent)]
    Core(#[from] CoreError),
    #[error(transparent)]
    Refused(#[from] AgentRunRefusal),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_actor_is_the_slug_behind_a_prefix() {
        assert_eq!(actor_of("darnold"), "agent:darnold");
        assert!(is_agent_actor("agent:darnold"));
        assert!(!is_agent_actor("matos-agent-writer"));
    }

    #[test]
    fn a_repository_target_keeps_a_valid_base_branch_only() {
        let repository: RepositoryRef = "acme/web".parse().unwrap();
        let target = RepositoryTarget::new(repository.clone(), Some(" develop ".into())).unwrap();
        assert_eq!(target.base_branch.as_deref(), Some("develop"));
        let blank = RepositoryTarget::new(repository.clone(), Some("  ".into())).unwrap();
        assert_eq!(blank.base_branch, None);
        assert!(RepositoryTarget::new(repository, Some("--upload-pack=x".into())).is_err());
    }

    #[test]
    fn extra_repositories_are_at_most_four_distinct_and_not_the_primary() {
        let primary: RepositoryRef = "acme/web".parse().unwrap();
        let named = |names: &[&str]| -> Vec<RepositoryRef> {
            names.iter().map(|name| name.parse().unwrap()).collect()
        };
        let four = named(&["acme/a", "acme/b", "acme/c", "acme/d"]);
        assert_eq!(
            ExtraRepositories::new(&primary, four.clone())
                .unwrap()
                .as_slice(),
            four
        );
        let refused = |names: &[&str]| {
            assert_eq!(
                ExtraRepositories::new(&primary, named(names)),
                Err(AgentRunRefusal::TooManyRepositories)
            );
        };
        refused(&["acme/a", "acme/b", "acme/c", "acme/d", "acme/e"]);
        refused(&["acme/a", "Acme/A"]);
        refused(&["ACME/web"]);
        assert!(ExtraRepositories::new(&primary, Vec::new()).is_ok());
    }

    #[test]
    fn refusals_have_stable_codes() {
        assert_eq!(
            AgentRunRefusal::TooManyRepositories.code(),
            "too_many_repositories"
        );
        assert_eq!(AgentRunRefusal::NoAssignee.code(), "card_without_agent");
        assert_eq!(AgentRunRefusal::AgentArchived.code(), "agent_archived");
        assert_eq!(AgentRunRefusal::AgentPaused.code(), "agent_paused");
        let refusal = AgentRunRefusal::NotConnected("mestier".into());
        assert_eq!(refusal.code(), "not_connected");
        assert!(refusal.to_string().contains("mestier"));
        assert_eq!(AgentRunRefusal::NoProvider.code(), "no_provider");
        let refusal = AgentRunRefusal::RepositoryNotGranted("acme/web".into());
        assert_eq!(refusal.code(), "repository_not_granted");
        assert!(refusal.to_string().contains("acme/web"));
        assert_eq!(
            AgentRunRefusal::GithubNotConnected.code(),
            "github_not_connected"
        );
        assert_eq!(
            AgentRunRefusal::ExecutorDisabled("x".into()).code(),
            "executor_disabled"
        );
        assert!(
            AgentRunRefusal::NoProvider
                .to_string()
                .starts_with("no LLM provider is connected")
        );
    }
}
