//! Drives Claude Code in print mode with stream-json on both sides, as
//! ai-remote does: the prompt goes on stdin, the session's events come back
//! on stdout, one JSON object per line. Checked against Claude Code 2.1.336.

use chrono::DateTime;
use matos_runner_protocol::{LimitKind, TurnEventKind};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::cli::{Driver, OUTPUT_MAX_CHARS, Parsed, Reaction, truncate};

/// The tools an agent may use without asking: the same set as the
/// Kubernetes executor. The runner has no sandbox for Claude: the agent acts
/// with the rights of the account that runs the runner.
pub const ALLOWED_TOOLS: &str = "Read,Edit,Write,Glob,Grep,Bash,Agent";

/// The tools a reviewer may use: it reads, searches and runs commands
/// (tests, `git diff`), and has no tool to edit a file. Claude has no
/// sandbox, so a command can still write: the runner checks the working copy
/// after the review and throws away whatever changed.
pub const REVIEW_TOOLS: &str = "Read,Glob,Grep,Bash";

/// Which Claude session a turn runs in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliSession {
    /// A first turn: Claude opens a session under this id, so the next turn
    /// can resume it.
    New(Uuid),
    Resume(String),
    /// A reviewer's turn: a new session, never saved, so nothing can resume
    /// it in place of the author's.
    Ephemeral,
}

pub struct ClaudeTurn<'a> {
    pub session: &'a CliSession,
    pub model: Option<&'a str>,
    pub instructions: &'a str,
    /// A reviewer's turn: only the reading tools exist, and any other is
    /// refused without asking.
    pub read_only: bool,
}

pub fn arguments(turn: &ClaudeTurn<'_>) -> Vec<String> {
    let permissions: &[&str] = if turn.read_only {
        &[
            "--permission-mode",
            "dontAsk",
            "--tools",
            REVIEW_TOOLS,
            "--allowedTools",
            REVIEW_TOOLS,
        ]
    } else {
        &[
            "--permission-mode",
            "acceptEdits",
            "--allowedTools",
            ALLOWED_TOOLS,
        ]
    };
    let mut arguments: Vec<String> = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
    ]
    .iter()
    .chain(permissions)
    .chain(&["--append-system-prompt"])
    .map(|argument| (*argument).to_owned())
    .collect();
    arguments.push(turn.instructions.to_owned());
    if let Some(model) = turn.model {
        arguments.extend(["--model".to_owned(), model.to_owned()]);
    }
    match turn.session {
        CliSession::New(id) => arguments.extend(["--session-id".to_owned(), id.to_string()]),
        CliSession::Resume(id) => arguments.extend(["--resume".to_owned(), id.clone()]),
        CliSession::Ephemeral => arguments.push("--no-session-persistence".to_owned()),
    }
    arguments
}

/// The prompt, as the one stdin line stream-json input expects.
pub fn user_message(prompt: &str) -> String {
    json!({
        "type": "user",
        "message": {"role": "user", "content": [{"type": "text", "text": prompt}]},
        "parent_tool_use_id": null,
        "session_id": "",
    })
    .to_string()
}

/// Claude's side of a turn: the prompt goes once, every line is parsed on
/// its own.
pub struct ClaudeDriver {
    prompt: String,
}

impl ClaudeDriver {
    pub fn new(prompt: &str) -> Self {
        Self {
            prompt: prompt.to_owned(),
        }
    }
}

impl Driver for ClaudeDriver {
    fn name(&self) -> &'static str {
        "Claude Code"
    }

    fn opening(&mut self) -> Vec<String> {
        vec![user_message(&std::mem::take(&mut self.prompt))]
    }

    fn line(&mut self, line: &Value) -> Reaction {
        Reaction {
            send: Vec::new(),
            parsed: parse(line),
        }
    }
}

pub fn parse(line: &Value) -> Vec<Parsed> {
    match line["type"].as_str() {
        Some("system") if line["subtype"] == "init" => line["session_id"]
            .as_str()
            .map(|id| Parsed::Started {
                cli_session_id: id.to_owned(),
            })
            .into_iter()
            .collect(),
        Some("assistant") => blocks(line)
            .iter()
            .filter_map(|block| match block["type"].as_str() {
                Some("text") => text(block, "text").map(|text| TurnEventKind::Text { text }),
                Some("thinking") => {
                    text(block, "thinking").map(|text| TurnEventKind::Thinking { text })
                }
                Some("tool_use") => Some(TurnEventKind::ToolUse {
                    id: block["id"].as_str().unwrap_or_default().to_owned(),
                    name: block["name"].as_str().unwrap_or_default().to_owned(),
                    input: block["input"].clone(),
                }),
                _ => None,
            })
            .map(Parsed::Event)
            .collect(),
        Some("user") => blocks(line)
            .iter()
            .filter(|block| block["type"] == "tool_result")
            .map(|block| {
                Parsed::Event(TurnEventKind::ToolResult {
                    id: block["tool_use_id"].as_str().unwrap_or_default().to_owned(),
                    ok: !block["is_error"].as_bool().unwrap_or(false),
                    output: truncate(&result_text(&block["content"]), OUTPUT_MAX_CHARS),
                })
            })
            .collect(),
        Some("stream_event") => {
            let delta = &line["event"]["delta"];
            match (line["event"]["type"].as_str(), delta["type"].as_str()) {
                (Some("content_block_delta"), Some("text_delta")) => text(delta, "text")
                    .map(|text| Parsed::Event(TurnEventKind::Delta { text }))
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            }
        }
        Some("result") => {
            let usage = &line["usage"];
            let ok = !line["is_error"].as_bool().unwrap_or(false);
            vec![
                Parsed::Event(TurnEventKind::Usage {
                    input_tokens: usage["input_tokens"].as_u64().unwrap_or(0),
                    output_tokens: usage["output_tokens"].as_u64().unwrap_or(0),
                    cost_usd: line["total_cost_usd"].as_f64(),
                }),
                Parsed::Finished {
                    ok,
                    summary: line["result"].as_str().map(str::to_owned),
                    limit: if ok { None } else { limit_of(line) },
                },
            ]
        }
        Some("rate_limit_event") => {
            let info = &line["rate_limit_info"];
            if info["status"] == "rejected" {
                vec![Parsed::Limited {
                    kind: LimitKind::Quota,
                    resets_at: info["resetsAt"]
                        .as_i64()
                        .and_then(|secs| DateTime::from_timestamp(secs, 0)),
                }]
            } else {
                Vec::new()
            }
        }
        _ => Vec::new(),
    }
}

/// Why a failed result failed, when it was the provider's limit.
fn limit_of(result: &Value) -> Option<LimitKind> {
    match result["error"].as_str() {
        Some("rate_limit") => return Some(LimitKind::Rate),
        Some("billing_error") => return Some(LimitKind::Credits),
        Some("authentication_failed" | "oauth_org_not_allowed") => return Some(LimitKind::Auth),
        _ => {}
    }
    match result["api_error_status"].as_u64() {
        Some(429) => Some(LimitKind::Rate),
        Some(402) => Some(LimitKind::Credits),
        Some(401) => Some(LimitKind::Auth),
        _ => None,
    }
}

fn blocks(line: &Value) -> Vec<Value> {
    line["message"]["content"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn text(block: &Value, field: &str) -> Option<String> {
    block[field]
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// A tool result's content is either a string or a list of blocks.
fn result_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_turn_opens_a_session_under_matos_id_and_the_next_resumes_it() {
        let id = Uuid::now_v7();
        let first = arguments(&ClaudeTurn {
            session: &CliSession::New(id),
            model: None,
            instructions: "Commit on the branch.",
            read_only: false,
        });
        assert!(
            first
                .windows(2)
                .any(|w| w == ["--session-id", id.to_string().as_str()])
        );
        assert!(!first.contains(&"--model".to_owned()));
        assert!(
            first
                .windows(2)
                .any(|w| w == ["--append-system-prompt", "Commit on the branch."])
        );

        let next = arguments(&ClaudeTurn {
            session: &CliSession::Resume("abc".into()),
            model: Some("claude-sonnet-5-5"),
            instructions: "",
            read_only: false,
        });
        assert!(next.windows(2).any(|w| w == ["--resume", "abc"]));
        assert!(
            next.windows(2)
                .any(|w| w == ["--model", "claude-sonnet-5-5"])
        );
        assert!(!next.contains(&"--session-id".to_owned()));
        assert!(
            next.windows(2)
                .any(|w| w == ["--permission-mode", "acceptEdits"])
        );
    }

    #[test]
    fn a_reviewer_reads_only_in_a_session_nobody_resumes() {
        let review = arguments(&ClaudeTurn {
            session: &CliSession::Ephemeral,
            model: None,
            instructions: "Review.",
            read_only: true,
        });

        let pair = |a: &str, b: &str| review.windows(2).any(|w| w == [a, b]);
        assert!(pair("--permission-mode", "dontAsk"));
        assert!(pair("--tools", "Read,Glob,Grep,Bash"));
        assert!(pair("--allowedTools", "Read,Glob,Grep,Bash"));
        assert!(pair("--append-system-prompt", "Review."));
        assert!(review.contains(&"--no-session-persistence".to_owned()));
        for absent in ["--session-id", "--resume", "acceptEdits", ALLOWED_TOOLS] {
            assert!(!review.contains(&absent.to_owned()), "{absent}");
        }
        assert!(
            !REVIEW_TOOLS
                .split(',')
                .any(|tool| ["Edit", "Write", "NotebookEdit", "Agent"].contains(&tool))
        );
    }

    #[test]
    fn the_prompt_is_one_stream_json_user_line() {
        let line: Value = serde_json::from_str(&user_message("Dis \"bonjour\"\nmerci")).unwrap();
        assert_eq!(line["type"], "user");
        assert_eq!(
            line["message"]["content"][0]["text"],
            "Dis \"bonjour\"\nmerci"
        );
        assert!(!user_message("a\nb").contains('\n'));
    }

    #[test]
    fn the_init_line_names_the_session() {
        let parsed = parse(&json!({"type": "system", "subtype": "init", "session_id": "s-1"}));
        assert_eq!(
            parsed,
            [Parsed::Started {
                cli_session_id: "s-1".into()
            }]
        );
    }

    #[test]
    fn assistant_blocks_become_text_thinking_and_tool_calls() {
        let parsed = parse(&json!({
            "type": "assistant",
            "message": {"content": [
                {"type": "thinking", "thinking": "Je regarde le parser"},
                {"type": "text", "text": "Je lance les tests."},
                {"type": "tool_use", "id": "toolu_1", "name": "Bash", "input": {"command": "cargo test"}},
            ]},
        }));
        assert_eq!(
            parsed,
            [
                Parsed::Event(TurnEventKind::Thinking {
                    text: "Je regarde le parser".into()
                }),
                Parsed::Event(TurnEventKind::Text {
                    text: "Je lance les tests.".into()
                }),
                Parsed::Event(TurnEventKind::ToolUse {
                    id: "toolu_1".into(),
                    name: "Bash".into(),
                    input: json!({"command": "cargo test"}),
                }),
            ]
        );
    }

    #[test]
    fn tool_results_are_paired_flagged_and_cut() {
        let long = "x".repeat(OUTPUT_MAX_CHARS + 10);
        let parsed = parse(&json!({
            "type": "user",
            "message": {"content": [
                {"type": "tool_result", "tool_use_id": "toolu_1", "content": [{"type": "text", "text": long}], "is_error": true},
            ]},
        }));
        let [Parsed::Event(TurnEventKind::ToolResult { id, ok, output })] = parsed.as_slice()
        else {
            panic!("one tool result expected, got {parsed:?}");
        };
        assert_eq!(id, "toolu_1");
        assert!(!ok);
        assert_eq!(output.chars().count(), OUTPUT_MAX_CHARS + 1);
    }

    #[test]
    fn text_deltas_stream_and_other_stream_events_are_ignored() {
        let delta = parse(&json!({
            "type": "stream_event",
            "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "Je "}},
        }));
        assert_eq!(
            delta,
            [Parsed::Event(TurnEventKind::Delta { text: "Je ".into() })]
        );
        let start = parse(&json!({"type": "stream_event", "event": {"type": "message_start"}}));
        assert!(start.is_empty());
    }

    #[test]
    fn the_result_ends_the_turn_with_its_usage() {
        let parsed = parse(&json!({
            "type": "result", "subtype": "success", "is_error": false,
            "result": "Le parser est en place.",
            "usage": {"input_tokens": 1200, "output_tokens": 340},
            "total_cost_usd": 0.042,
        }));
        assert_eq!(
            parsed,
            [
                Parsed::Event(TurnEventKind::Usage {
                    input_tokens: 1200,
                    output_tokens: 340,
                    cost_usd: Some(0.042),
                }),
                Parsed::Finished {
                    ok: true,
                    summary: Some("Le parser est en place.".into()),
                    limit: None,
                },
            ]
        );
    }

    #[test]
    fn a_failed_result_tells_a_provider_limit_apart() {
        let limit = |result: Value| match parse(&result).pop() {
            Some(Parsed::Finished { limit, .. }) => limit,
            other => panic!("a finished turn expected, got {other:?}"),
        };
        assert_eq!(
            limit(json!({"type": "result", "is_error": true, "api_error_status": 429})),
            Some(LimitKind::Rate)
        );
        assert_eq!(
            limit(json!({"type": "result", "is_error": true, "error": "billing_error"})),
            Some(LimitKind::Credits)
        );
        assert_eq!(
            limit(json!({"type": "result", "is_error": true, "api_error_status": 500})),
            None
        );
    }

    #[test]
    fn a_rejected_rate_limit_is_a_spent_quota_with_its_reset() {
        let parsed = parse(&json!({
            "type": "rate_limit_event",
            "rate_limit_info": {"status": "rejected", "resetsAt": 1_796_000_000},
        }));
        assert_eq!(
            parsed,
            [Parsed::Limited {
                kind: LimitKind::Quota,
                resets_at: DateTime::from_timestamp(1_796_000_000, 0),
            }]
        );
        let allowed = parse(&json!({
            "type": "rate_limit_event",
            "rate_limit_info": {"status": "allowed"},
        }));
        assert!(allowed.is_empty());
    }
}
