//! A session ties a card to an agent on one runner: the runner keeps the
//! session's workspace, branch and CLI session from one turn to the next.
//! Each turn is a run; a reply on the card starts the next turn.

pub mod ports;
pub mod review;
pub mod service;

use chrono::{DateTime, Duration, Utc};
use matos_common::{AgentId, CardId, CoreError, OrganizationId, SessionId};
pub use matos_runner_protocol::IntegrationMode;
use uuid::Uuid;

use self::review::ReviewLoop;
use crate::domain::runner::{RunnerHarness, RunnerId};

/// An integration the runner has not answered for this long is taken for
/// lost: it may be asked again.
pub const INTEGRATION_ANSWER_WITHIN_MINUTES: i64 = 10;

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
    pub integration: Integration,
    /// Where the review of the session's work by another agent stands.
    pub review: ReviewLoop,
}

/// The latest integration of the session's branch: asked, then answered by
/// the runner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Integration {
    /// The request the runner has not answered yet.
    pub pending: Option<Uuid>,
    pub requested_at: Option<DateTime<Utc>>,
    pub mode: Option<IntegrationMode>,
    /// The branch it lands on.
    pub target: Option<String>,
    /// Whether the last answered integration succeeded.
    pub ok: Option<bool>,
    /// When an integration last succeeded.
    pub integrated_at: Option<DateTime<Utc>>,
    /// The pull request of the last successful integration in that mode.
    pub url: Option<String>,
    /// Why the last integration failed, or the runner's note on it.
    pub reason: Option<String>,
}

impl Integration {
    /// A request is waiting for its runner, and not for so long that it is
    /// taken for lost.
    pub fn is_waiting(&self, now: DateTime<Utc>) -> bool {
        self.pending.is_some()
            && self
                .requested_at
                .is_some_and(|at| now - at < Duration::minutes(INTEGRATION_ANSWER_WITHIN_MINUTES))
    }
}

pub fn integration_mode_name(mode: IntegrationMode) -> &'static str {
    match mode {
        IntegrationMode::PullRequest => "pull_request",
        IntegrationMode::Direct => "direct",
    }
}

pub fn integration_mode_from_name(name: &str) -> Result<IntegrationMode, CoreError> {
    match name {
        "pull_request" => Ok(IntegrationMode::PullRequest),
        "direct" => Ok(IntegrationMode::Direct),
        other => Err(CoreError::Invalid(format!(
            "unknown integration mode {other}: pull_request or direct"
        ))),
    }
}

/// A branch name a target may take: what git accepts, without the forms an
/// option or a range could hide in.
pub fn valid_branch_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 200
        && !name.starts_with(['-', '/', '.'])
        && !name.ends_with(['/', '.'])
        && !name.ends_with(".lock")
        && !name.contains("..")
        && !name.contains("//")
        && !name.contains("@{")
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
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
            integration: Integration::default(),
            review: ReviewLoop::default(),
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
    fn an_integration_waits_for_its_runner_ten_minutes_at_most() {
        let now = Utc::now();
        let mut integration = Integration::default();
        assert!(!integration.is_waiting(now));
        integration.pending = Some(Uuid::now_v7());
        integration.requested_at = Some(now - Duration::minutes(9));
        assert!(integration.is_waiting(now));
        integration.requested_at = Some(now - Duration::minutes(10));
        assert!(!integration.is_waiting(now));
    }

    #[test]
    fn a_target_branch_is_a_plain_branch_name() {
        for valid in ["main", "release/1.2", "feat_x-y"] {
            assert!(valid_branch_name(valid), "{valid}");
        }
        for invalid in [
            "",
            "-f",
            "/main",
            "main/",
            "a..b",
            "a b",
            "main.lock",
            "a@{1}",
            ".hidden",
            "a//b",
        ] {
            assert!(!valid_branch_name(invalid), "{invalid:?}");
        }
    }

    #[test]
    fn a_mode_round_trips() {
        for mode in [IntegrationMode::PullRequest, IntegrationMode::Direct] {
            assert_eq!(
                integration_mode_from_name(integration_mode_name(mode)).unwrap(),
                mode
            );
        }
        assert!(integration_mode_from_name("merge").is_err());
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
