//! The runners: services on a person's machines that drive a coding agent's
//! CLI (Claude Code, Codex) and talk to matos only through Iggy. matos keeps
//! what each one announced, to address a turn to one that is online.

pub mod ports;
pub mod turn;

use chrono::{DateTime, Duration, Utc};
use matos_common::CoreError;
use matos_runner_protocol::RunnerAnnounced;
pub use matos_runner_protocol::{Harness as RunnerHarness, HarnessInfo, RunnerId};

use crate::domain::{
    crew::CrewAgent,
    execution::harness::Harness,
    session::{IntegrationMode, review::ReviewSettings},
};

/// A runner is online while its last announcement is younger than this many
/// heartbeats: one missed beat is not enough to call it gone.
pub const MISSED_HEARTBEATS: i64 = 3;

/// The agent configuration key that pins an agent to a runner.
pub const AGENT_RUNNER_KEY: &str = "runner_id";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Runner {
    pub id: RunnerId,
    pub name: String,
    pub harnesses: Vec<HarnessInfo>,
    pub labels: Vec<String>,
    pub heartbeat_secs: u32,
    pub last_seen_at: DateTime<Utc>,
}

impl Runner {
    pub fn announced(announcement: RunnerAnnounced, now: DateTime<Utc>) -> Self {
        Self {
            id: announcement.runner_id,
            name: announcement.name,
            harnesses: announcement.harnesses,
            labels: announcement.labels,
            heartbeat_secs: announcement.heartbeat_secs.max(1),
            last_seen_at: now,
        }
    }

    /// The moment after which, without a new announcement, it is gone.
    pub fn silent_after(&self) -> DateTime<Utc> {
        self.last_seen_at + Duration::seconds(i64::from(self.heartbeat_secs) * MISSED_HEARTBEATS)
    }

    pub fn is_online(&self, now: DateTime<Utc>) -> bool {
        now <= self.silent_after()
    }
}

/// How matos reaches the runners, set by the API's configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerSettings {
    /// The URL the runner clones; `{repository}` becomes `owner/name`.
    pub git_url_template: String,
    /// The branch a session starts from when the person names none.
    pub default_base_branch: String,
    /// A turn running longer is stopped by its runner.
    pub deadline_secs: u32,
    /// Runners push the session branch to the forge after a turn that
    /// added commits, behind their guard.
    pub push: bool,
    /// How a session is integrated when the person names no mode.
    pub integration_mode: IntegrationMode,
    /// The branch a session is integrated into when the person names none;
    /// `None` takes the session's base branch.
    pub target_branch: Option<String>,
    /// Whether the work is reviewed by another agent, and how far the
    /// correction loop goes.
    pub review: ReviewSettings,
}

impl RunnerSettings {
    pub fn clone_url(&self, repository: &str) -> String {
        self.git_url_template.replace("{repository}", repository)
    }
}

/// Why no runner can take an agent's turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoRunner {
    /// The agent names a runner that never announced itself.
    Unknown(String),
    /// The agent's runner stopped announcing itself.
    Offline(String),
    /// No runner is online.
    NoneOnline,
    /// Several are online and the agent names none of them.
    Ambiguous(Vec<String>),
}

impl std::fmt::Display for NoRunner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown(id) => write!(
                f,
                "le runner {id} de l'agent ne s'est jamais annoncé : lancez-le ou changez le réglage runner_id de l'agent"
            ),
            Self::Offline(id) => write!(f, "le runner {id} de l'agent n'est pas en ligne"),
            Self::NoneOnline => {
                f.write_str("aucun runner n'est en ligne : lancez matos-runner sur une machine")
            }
            Self::Ambiguous(ids) => write!(
                f,
                "plusieurs runners sont en ligne ({}) : choisissez-en un avec le réglage runner_id de l'agent",
                ids.join(", ")
            ),
        }
    }
}

/// The runner that takes an agent's first turn on a card: the one the agent
/// names in its configuration, else the only one online.
pub fn choose_runner(
    agent: &CrewAgent,
    runners: &[Runner],
    now: DateTime<Utc>,
) -> Result<RunnerId, NoRunner> {
    let pinned = agent
        .config
        .as_map()
        .get(AGENT_RUNNER_KEY)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|id| !id.is_empty());
    if let Some(pinned) = pinned {
        return match runners.iter().find(|runner| runner.id.as_str() == pinned) {
            None => Err(NoRunner::Unknown(pinned.to_owned())),
            Some(runner) if !runner.is_online(now) => Err(NoRunner::Offline(pinned.to_owned())),
            Some(runner) => Ok(runner.id.clone()),
        };
    }
    let online: Vec<&Runner> = runners
        .iter()
        .filter(|runner| runner.is_online(now))
        .collect();
    match online.as_slice() {
        [] => Err(NoRunner::NoneOnline),
        [only] => Ok(only.id.clone()),
        several => Err(NoRunner::Ambiguous(
            several
                .iter()
                .map(|runner| runner.id.as_str().to_owned())
                .collect(),
        )),
    }
}

/// The CLI an agent runs on a runner: the harness of its model, Claude Code
/// when no harness takes it. `None` for a harness no runner drives yet.
pub fn runner_harness_of(agent_model: &str) -> Option<RunnerHarness> {
    match crate::domain::execution::harness_of_agent(agent_model) {
        None | Some(Harness::ClaudeCode) => Some(RunnerHarness::Claude),
        Some(Harness::Codex) => Some(RunnerHarness::Codex),
        Some(Harness::MistralVibe | Harness::Antigravity) => None,
    }
}

pub fn harness_name(harness: RunnerHarness) -> &'static str {
    match harness {
        RunnerHarness::Claude => "claude",
        RunnerHarness::Codex => "codex",
    }
}

pub fn harness_from_name(name: &str) -> Result<RunnerHarness, CoreError> {
    match name {
        "claude" => Ok(RunnerHarness::Claude),
        "codex" => Ok(RunnerHarness::Codex),
        other => Err(CoreError::Internal(format!("unknown harness {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn runner(id: &str, seen_secs_ago: i64, now: DateTime<Utc>) -> Runner {
        Runner {
            id: RunnerId::try_from(id.to_owned()).unwrap(),
            name: id.to_owned(),
            harnesses: vec![],
            labels: vec![],
            heartbeat_secs: 30,
            last_seen_at: now - Duration::seconds(seen_secs_ago),
        }
    }

    fn agent(config: serde_json::Value) -> CrewAgent {
        let mut agent =
            crate::domain::crew::tests::agent(matos_common::OrganizationId::new(), "dev");
        agent.config = config.try_into().unwrap();
        agent
    }

    #[test]
    fn a_runner_is_online_for_three_heartbeats() {
        let now = Utc::now();
        assert!(runner("a", 0, now).is_online(now));
        assert!(runner("a", 90, now).is_online(now));
        assert!(!runner("a", 91, now).is_online(now));
    }

    #[test]
    fn the_agents_runner_wins_over_the_others() {
        let now = Utc::now();
        let runners = [runner("poste", 1, now), runner("vm2", 1, now)];
        let chosen = choose_runner(&agent(json!({"runner_id": "vm2"})), &runners, now).unwrap();
        assert_eq!(chosen.as_str(), "vm2");
    }

    #[test]
    fn the_only_online_runner_takes_an_agent_without_one() {
        let now = Utc::now();
        let runners = [runner("poste", 1, now), runner("vieux", 3600, now)];
        let chosen = choose_runner(&agent(json!({})), &runners, now).unwrap();
        assert_eq!(chosen.as_str(), "poste");
    }

    #[test]
    fn two_online_runners_and_no_choice_is_refused() {
        let now = Utc::now();
        let runners = [runner("poste", 1, now), runner("vm2", 1, now)];
        assert_eq!(
            choose_runner(&agent(json!({})), &runners, now),
            Err(NoRunner::Ambiguous(vec!["poste".into(), "vm2".into()]))
        );
    }

    #[test]
    fn an_unknown_or_offline_agent_runner_is_refused() {
        let now = Utc::now();
        let runners = [runner("poste", 1, now), runner("vieux", 3600, now)];
        assert_eq!(
            choose_runner(&agent(json!({"runner_id": "absent"})), &runners, now),
            Err(NoRunner::Unknown("absent".into()))
        );
        assert_eq!(
            choose_runner(&agent(json!({"runner_id": "vieux"})), &runners, now),
            Err(NoRunner::Offline("vieux".into()))
        );
        assert_eq!(
            choose_runner(&agent(json!({})), &[], now),
            Err(NoRunner::NoneOnline)
        );
    }

    #[test]
    fn the_harness_follows_the_agents_model_and_defaults_to_claude() {
        assert_eq!(
            runner_harness_of("claude-opus-5"),
            Some(RunnerHarness::Claude)
        );
        assert_eq!(runner_harness_of(""), Some(RunnerHarness::Claude));
        assert_eq!(runner_harness_of("gpt-6-sol"), Some(RunnerHarness::Codex));
    }

    #[test]
    fn the_clone_url_names_the_repository() {
        let settings = RunnerSettings {
            git_url_template: "git@github.com:{repository}.git".into(),
            default_base_branch: "main".into(),
            deadline_secs: 3600,
            push: true,
            integration_mode: IntegrationMode::PullRequest,
            target_branch: None,
            review: ReviewSettings::default(),
        };
        assert_eq!(
            settings.clone_url("acme/web"),
            "git@github.com:acme/web.git"
        );
    }
}
