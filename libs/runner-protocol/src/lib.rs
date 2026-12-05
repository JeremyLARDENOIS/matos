//! The contract between matos and its runners: the services that drive a
//! coding agent's CLI (Claude Code, Codex) on a machine that holds the
//! repository and the CLI's own sign-in.
//!
//! matos sends [`Job`]s on [`JOBS_TOPIC`]; a runner answers with
//! [`RunnerEvent`]s on [`EVENTS_TOPIC`]. Both travel in a versioned
//! [`Envelope`] and depend on nothing else in matos, so a runner builds
//! without the rest of the workspace.
//!
//! A runner never sees matos's database nor its secrets: it works with the
//! CLI and git credentials of the machine it runs on.

pub mod event;
pub mod job;

use std::fmt;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use uuid::Uuid;

pub use event::{
    CommitRef, HarnessInfo, LimitKind, Outcome, PushReport, RunnerAnnounced, RunnerEvent,
    SessionIntegrated, SessionStarted, TurnAccepted, TurnEvent, TurnEventKind, TurnFinished,
    TurnLimited,
};
pub use job::{
    IntegrationMode, Job, Limits, SessionIntegrate, TurnCancel, TurnRole, TurnStart, Workspace,
};

/// The version this crate writes, and the only one it reads.
///
/// A field added with a default (`turn.start.push`, `turn.start.role`,
/// `turn.finished.push`) keeps the version: both sides still read the other's messages. A new
/// message type (`session.integrate`, `session.integrated`) keeps it too: a
/// side that does not know it drops it as malformed, and matos lets an
/// unanswered integration be asked again after a while.
pub const VERSION: u16 = 1;

/// matos → runners.
pub const JOBS_TOPIC: &str = "runner.jobs";
/// Runners → matos.
pub const EVENTS_TOPIC: &str = "runner.events";

/// Every message on the wire: the version first, so a reader refuses a
/// message it does not understand instead of misreading it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope<T> {
    pub version: u16,
    /// Unique per message: a message delivered twice carries the same id, so
    /// the receiver can drop the second copy.
    pub message_id: Uuid,
    pub sent_at: DateTime<Utc>,
    #[serde(flatten)]
    pub body: T,
}

impl<T: Serialize + DeserializeOwned> Envelope<T> {
    pub fn new(body: T) -> Self {
        Self {
            version: VERSION,
            message_id: Uuid::now_v7(),
            sent_at: Utc::now(),
            body,
        }
    }

    pub fn encode(&self) -> Result<Vec<u8>, ProtocolError> {
        serde_json::to_vec(self).map_err(ProtocolError::Malformed)
    }

    /// Refuses another version before reading the body: its shape may differ.
    pub fn decode(bytes: &[u8]) -> Result<Self, ProtocolError> {
        #[derive(Deserialize)]
        struct VersionOnly {
            version: u16,
        }
        let VersionOnly { version } =
            serde_json::from_slice(bytes).map_err(ProtocolError::Malformed)?;
        if version != VERSION {
            return Err(ProtocolError::UnsupportedVersion(version));
        }
        serde_json::from_slice(bytes).map_err(ProtocolError::Malformed)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    #[error("runner protocol version {0} is not supported (this side speaks {VERSION})")]
    UnsupportedVersion(u16),
    #[error("malformed runner message: {0}")]
    Malformed(serde_json::Error),
    #[error("invalid runner id: {0}")]
    InvalidRunnerId(&'static str),
}

/// A runner's name for itself, set in its configuration and stable across
/// restarts: sessions stay on the runner that holds their workspace.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RunnerId(String);

impl RunnerId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for RunnerId {
    type Error = ProtocolError;

    /// 1 to 63 lowercase letters, digits and inner dashes, like a host name.
    fn try_from(value: String) -> Result<Self, Self::Error> {
        if value.is_empty() || value.len() > 63 {
            return Err(ProtocolError::InvalidRunnerId("1 to 63 characters"));
        }
        let allowed = value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
        if !allowed || value.starts_with('-') || value.ends_with('-') {
            return Err(ProtocolError::InvalidRunnerId(
                "lowercase letters, digits and inner dashes only",
            ));
        }
        Ok(Self(value))
    }
}

impl From<RunnerId> for String {
    fn from(id: RunnerId) -> Self {
        id.0
    }
}

impl fmt::Display for RunnerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The coding agent CLI a turn runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Harness {
    Claude,
    Codex,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_runner_id_is_a_host_like_name() {
        assert!(RunnerId::try_from("poste-local".to_owned()).is_ok());
        assert!(RunnerId::try_from("vm2".to_owned()).is_ok());
        for refused in [
            "",
            "Poste",
            "poste_local",
            "-poste",
            "poste-",
            "poste local",
        ] {
            assert!(
                RunnerId::try_from(refused.to_owned()).is_err(),
                "{refused:?} should be refused"
            );
        }
        assert!(RunnerId::try_from("a".repeat(64)).is_err());
    }

    #[test]
    fn a_runner_id_is_checked_when_read_from_the_wire() {
        let refused: Result<RunnerId, _> = serde_json::from_value(json!("Not Valid"));
        assert!(refused.is_err());
    }

    #[test]
    fn another_version_is_refused_before_its_body_is_read() {
        let bytes = serde_json::to_vec(&json!({
            "version": 2,
            "message_id": Uuid::nil(),
            "sent_at": "2026-12-05T10:00:00Z",
            "type": "something.new",
        }))
        .unwrap();

        let refused = Envelope::<Job>::decode(&bytes).unwrap_err();

        assert!(matches!(refused, ProtocolError::UnsupportedVersion(2)));
    }

    #[test]
    fn an_unknown_message_type_is_malformed() {
        let bytes = serde_json::to_vec(&json!({
            "version": VERSION,
            "message_id": Uuid::nil(),
            "sent_at": "2026-12-05T10:00:00Z",
            "type": "turn.explode",
        }))
        .unwrap();

        assert!(matches!(
            Envelope::<Job>::decode(&bytes),
            Err(ProtocolError::Malformed(_))
        ));
    }
}
