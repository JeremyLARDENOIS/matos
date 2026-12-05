//! Runners → matos, on [`crate::EVENTS_TOPIC`].

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{Harness, RunnerId};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum RunnerEvent {
    #[serde(rename = "runner.announced")]
    RunnerAnnounced(RunnerAnnounced),
    #[serde(rename = "turn.accepted")]
    TurnAccepted(TurnAccepted),
    #[serde(rename = "session.started")]
    SessionStarted(SessionStarted),
    #[serde(rename = "turn.event")]
    TurnEvent(TurnEvent),
    #[serde(rename = "turn.finished")]
    TurnFinished(TurnFinished),
    #[serde(rename = "turn.limited")]
    TurnLimited(TurnLimited),
}

impl RunnerEvent {
    /// The partition key: a session's events stay in order. A runner's
    /// announcement belongs to no session.
    pub fn session_id(&self) -> Option<Uuid> {
        match self {
            Self::RunnerAnnounced(_) => None,
            Self::TurnAccepted(event) => Some(event.session_id),
            Self::SessionStarted(event) => Some(event.session_id),
            Self::TurnEvent(event) => Some(event.session_id),
            Self::TurnFinished(event) => Some(event.session_id),
            Self::TurnLimited(event) => Some(event.session_id),
        }
    }
}

/// Sent at start, then every `heartbeat_secs`: a runner whose announcement
/// is older than a few heartbeats is gone, and its turns fail.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunnerAnnounced {
    pub runner_id: RunnerId,
    /// A human name, such as the machine's.
    pub name: String,
    pub harnesses: Vec<HarnessInfo>,
    pub labels: Vec<String>,
    pub heartbeat_secs: u32,
}

/// What the runner found of one CLI on its machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessInfo {
    pub harness: Harness,
    /// As the CLI reports it; `None` when it could not be read.
    pub version: Option<String>,
    /// Whether the CLI is signed in; `None` when the CLI offers no way to
    /// tell. The runner reads the status, never the credentials.
    pub signed_in: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnAccepted {
    pub run_id: Uuid,
    pub session_id: Uuid,
    pub runner_id: RunnerId,
}

/// The CLI opened a session of its own: matos keeps its id to resume it on
/// the next turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStarted {
    pub run_id: Uuid,
    pub session_id: Uuid,
    pub harness: Harness,
    pub cli_session_id: String,
}

/// One thing the agent did during a turn, in order: `seq` starts at 1 for
/// each turn, and a `seq` already received is a duplicate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TurnEvent {
    pub run_id: Uuid,
    pub session_id: Uuid,
    pub seq: u64,
    pub event: TurnEventKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TurnEventKind {
    /// A complete message of the agent.
    Text {
        text: String,
    },
    /// A piece of a message being written: shown live, never stored; the
    /// complete `Text` follows.
    Delta {
        text: String,
    },
    Thinking {
        text: String,
    },
    ToolUse {
        /// Pairs the call with its `ToolResult`.
        id: String,
        name: String,
        input: Value,
    },
    ToolResult {
        id: String,
        ok: bool,
        output: String,
    },
    /// What the CLI reported it used; its cost is not a bill.
    Usage {
        input_tokens: u64,
        output_tokens: u64,
        cost_usd: Option<f64>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TurnFinished {
    pub run_id: Uuid,
    pub session_id: Uuid,
    pub outcome: Outcome,
    /// The agent's last words, or the reason it failed.
    pub summary: Option<String>,
    /// The session branch's head after the turn.
    pub head: Option<String>,
    /// The commits this turn added to the session branch, oldest first.
    pub commits: Vec<CommitRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRef {
    pub sha: String,
    pub subject: String,
}

/// The provider refused the turn; `TurnFinished` follows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnLimited {
    pub run_id: Uuid,
    pub session_id: Uuid,
    pub kind: LimitKind,
    /// When the provider says the limit lifts, if it says so.
    pub resets_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitKind {
    /// Too many requests for now; it lifts within minutes.
    Rate,
    /// The plan's usage is spent until it resets.
    Quota,
    /// No credits left on the account.
    Credits,
    /// The CLI is not signed in, or its sign-in was refused.
    Auth,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::Envelope;

    fn runner() -> RunnerId {
        RunnerId::try_from("poste-local".to_owned()).unwrap()
    }

    fn events() -> Vec<RunnerEvent> {
        let (run_id, session_id) = (Uuid::now_v7(), Uuid::now_v7());
        vec![
            RunnerEvent::RunnerAnnounced(RunnerAnnounced {
                runner_id: runner(),
                name: "poste de Jérémy".into(),
                harnesses: vec![HarnessInfo {
                    harness: Harness::Codex,
                    version: Some("0.167.0".into()),
                    signed_in: Some(true),
                }],
                labels: vec!["local".into()],
                heartbeat_secs: 30,
            }),
            RunnerEvent::TurnAccepted(TurnAccepted {
                run_id,
                session_id,
                runner_id: runner(),
            }),
            RunnerEvent::SessionStarted(SessionStarted {
                run_id,
                session_id,
                harness: Harness::Claude,
                cli_session_id: "5f0c…".into(),
            }),
            RunnerEvent::TurnEvent(TurnEvent {
                run_id,
                session_id,
                seq: 1,
                event: TurnEventKind::ToolUse {
                    id: "toolu_1".into(),
                    name: "Bash".into(),
                    input: json!({"command": "cargo test"}),
                },
            }),
            RunnerEvent::TurnFinished(TurnFinished {
                run_id,
                session_id,
                outcome: Outcome::Completed,
                summary: Some("Le parser est en place.".into()),
                head: Some("abc123".into()),
                commits: vec![CommitRef {
                    sha: "abc123".into(),
                    subject: "feat(parser): parse the header".into(),
                }],
            }),
            RunnerEvent::TurnLimited(TurnLimited {
                run_id,
                session_id,
                kind: LimitKind::Quota,
                resets_at: Some("2026-12-05T15:00:00Z".parse().unwrap()),
            }),
        ]
    }

    #[test]
    fn events_round_trip_through_the_envelope() {
        for event in events() {
            let envelope = Envelope::new(event);
            let decoded = Envelope::<RunnerEvent>::decode(&envelope.encode().unwrap()).unwrap();
            assert_eq!(decoded, envelope);
        }
    }

    #[test]
    fn only_the_announcement_belongs_to_no_session() {
        for event in events() {
            let announced = matches!(event, RunnerEvent::RunnerAnnounced(_));
            assert_eq!(event.session_id().is_none(), announced);
        }
    }

    /// The wire format is the contract: this test freezes a turn event.
    #[test]
    fn a_turn_event_has_a_stable_wire_format() {
        let event = RunnerEvent::TurnEvent(TurnEvent {
            run_id: Uuid::nil(),
            session_id: Uuid::nil(),
            seq: 3,
            event: TurnEventKind::Delta {
                text: "Je regarde".into(),
            },
        });

        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({
                "type": "turn.event",
                "run_id": "00000000-0000-0000-0000-000000000000",
                "session_id": "00000000-0000-0000-0000-000000000000",
                "seq": 3,
                "event": { "kind": "delta", "text": "Je regarde" },
            })
        );
    }
}
