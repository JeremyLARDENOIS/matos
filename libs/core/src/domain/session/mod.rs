//! A session ties a card to an agent on one runner: the runner keeps the
//! session's workspace, branch and CLI session from one turn to the next.
//! Each turn is a run; a reply on the card starts the next turn.

pub mod ports;
pub mod service;

use chrono::{DateTime, Utc};
use matos_common::{AgentId, CardId, CoreError, OrganizationId, SessionId};

use crate::domain::runner::{RunnerHarness, RunnerId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStatus {
    Active,
    /// Ended on purpose: the next turn opens a new session.
    Closed,
    /// Its runner lost the workspace.
    Lost,
}

impl SessionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Closed => "closed",
            Self::Lost => "lost",
        }
    }
}

impl TryFrom<&str> for SessionStatus {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "active" => Ok(Self::Active),
            "closed" => Ok(Self::Closed),
            "lost" => Ok(Self::Lost),
            other => Err(CoreError::Internal(format!(
                "unknown session status {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: SessionId,
    pub organization_id: OrganizationId,
    pub card_id: CardId,
    pub agent_id: AgentId,
    /// Chosen on the first turn, then fixed: the workspace lives there.
    pub runner_id: RunnerId,
    pub harness: RunnerHarness,
    /// The CLI's own session, reported by the runner: the next turns resume
    /// it. `None` until the first turn started the CLI.
    pub cli_session_id: Option<String>,
    pub branch: String,
    pub status: SessionStatus,
    pub created_at: DateTime<Utc>,
    pub last_turn_at: Option<DateTime<Utc>>,
}

/// Where a session opens: its card and agent, on a runner, with a CLI.
#[derive(Debug, Clone, Copy)]
pub struct SessionOwner {
    pub organization_id: OrganizationId,
    pub card_id: CardId,
    pub agent_id: AgentId,
}

impl Session {
    pub fn open(
        owner: SessionOwner,
        runner_id: RunnerId,
        harness: RunnerHarness,
        now: DateTime<Utc>,
    ) -> Self {
        let id = SessionId::new();
        Self {
            id,
            organization_id: owner.organization_id,
            card_id: owner.card_id,
            agent_id: owner.agent_id,
            runner_id,
            harness,
            cli_session_id: None,
            branch: branch_of(id),
            status: SessionStatus::Active,
            created_at: now,
            last_turn_at: None,
        }
    }

    /// The CLI has no context yet: the turn's prompt must carry the whole
    /// task, not only the latest reply.
    pub fn starts_fresh(&self) -> bool {
        self.cli_session_id.is_none()
    }
}

/// `matos/` and the random end of the session id: the start of a UUID v7 is
/// a timestamp, shared by the sessions of the same minute.
pub fn branch_of(id: SessionId) -> String {
    let simple = id.0.simple().to_string();
    let tail = simple
        .get(simple.len().saturating_sub(10)..)
        .unwrap_or(&simple);
    format!("matos/{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_opens_active_on_its_own_branch_without_a_cli_session() {
        let owner = SessionOwner {
            organization_id: OrganizationId::new(),
            card_id: CardId::new(),
            agent_id: AgentId::new(),
        };
        let runner = RunnerId::try_from("poste".to_owned()).unwrap();
        let first = Session::open(owner, runner.clone(), RunnerHarness::Claude, Utc::now());
        let second = Session::open(owner, runner, RunnerHarness::Claude, Utc::now());

        assert_eq!(first.status, SessionStatus::Active);
        assert!(first.starts_fresh());
        assert!(first.branch.starts_with("matos/"));
        assert_eq!(first.branch.len(), "matos/".len() + 10);
        assert_ne!(first.branch, second.branch);
    }

    #[test]
    fn a_status_round_trips() {
        for status in [
            SessionStatus::Active,
            SessionStatus::Closed,
            SessionStatus::Lost,
        ] {
            assert_eq!(SessionStatus::try_from(status.as_str()).unwrap(), status);
        }
        assert!(SessionStatus::try_from("gone").is_err());
    }
}
