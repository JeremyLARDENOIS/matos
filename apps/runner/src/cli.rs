//! What the turn loop needs from a CLI driver, whichever CLI it drives:
//! the lines to write to the CLI, and what the CLI's lines mean for the
//! turn.

use chrono::{DateTime, Utc};
use matos_runner_protocol::{LimitKind, TurnEventKind};
use serde_json::Value;

/// A tool result is cut to this many characters before it leaves the
/// runner: matos keeps less, and a full output belongs in the run's journal.
pub const OUTPUT_MAX_CHARS: usize = 4_000;

/// What one line of a CLI's output means for the turn.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    /// The CLI opened, or resumed, its session.
    Started {
        cli_session_id: String,
    },
    Event(TurnEventKind),
    /// The turn is over: the CLI reports its result.
    Finished {
        ok: bool,
        summary: Option<String>,
        limit: Option<LimitKind>,
    },
    Limited {
        kind: LimitKind,
        resets_at: Option<DateTime<Utc>>,
    },
}

/// What the runner does with one line of the CLI's output.
#[derive(Debug, Default, PartialEq)]
pub struct Reaction {
    /// Lines to write to the CLI's stdin, without their newline.
    pub send: Vec<String>,
    pub parsed: Vec<Parsed>,
}

/// One CLI's side of a turn. A driver does no I/O: the turn loop writes
/// what it asks for and publishes what it understood.
pub trait Driver: Send {
    /// The CLI's name in a turn's failure.
    fn name(&self) -> &'static str;
    /// The lines to write once the CLI started.
    fn opening(&mut self) -> Vec<String>;
    fn line(&mut self, line: &Value) -> Reaction;
    /// The lines that ask the CLI to stop its turn, when it can be asked;
    /// empty when the CLI is only stopped by a signal.
    fn interrupt(&mut self) -> Vec<String> {
        Vec::new()
    }
}

pub fn truncate(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text.to_owned(),
    }
}
