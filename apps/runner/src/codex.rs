//! Drives Codex through `codex app-server --stdio`, as ai-remote does:
//! newline-delimited JSON-RPC without the `jsonrpc` field. The runner sends
//! `initialize`, the `initialized` notification, `thread/start` (or
//! `thread/resume` with the thread of the session), then `turn/start` with
//! the prompt, and reads the turn's notifications until `turn/completed`.
//! Checked against codex-cli 0.174.0 and the JSON schema it generates
//! (`codex app-server generate-json-schema`).
//!
//! Codex keeps its own sandbox: the session's working copy is writable,
//! the network is closed and Codex never asks for an approval. Its `.git`
//! is made writable too, so the agent can commit on the session branch:
//! Codex protects it otherwise.

use std::collections::{HashMap, HashSet};

use chrono::DateTime;
use matos_runner_protocol::{LimitKind, TurnEventKind};
use serde_json::{Map, Value, json};

use crate::cli::{Driver, OUTPUT_MAX_CHARS, Parsed, Reaction, truncate};

const INITIALIZE: &str = "initialize";
const THREAD: &str = "thread";
const TURN: &str = "turn";
const INTERRUPT: &str = "interrupt";

/// What one turn asks of Codex.
#[derive(Debug, Clone)]
pub struct CodexTurn {
    /// The session's working copy, as an absolute path.
    pub cwd: String,
    /// `None` keeps Codex's own default model.
    pub model: Option<String>,
    pub instructions: String,
    pub prompt: String,
    /// The thread to resume, `None` for a new one.
    pub resume: Option<String>,
    /// A reviewer's turn: Codex's read-only sandbox, in a thread Codex does
    /// not keep, so nothing can resume it in place of the author's.
    pub read_only: bool,
}

/// The arguments of `codex app-server`. The sandbox is set here, for the
/// whole server, and again on the thread and the turn. A reviewer reads
/// only: the working copy, `.git` included, stays as the author left it.
pub fn arguments(cwd: &str, read_only: bool) -> Vec<String> {
    if read_only {
        return [
            "app-server",
            "--stdio",
            "-c",
            "sandbox_mode=\"read-only\"",
            "-c",
            "approval_policy=\"never\"",
        ]
        .iter()
        .map(|argument| (*argument).to_owned())
        .collect();
    }
    let git = Value::String(git_dir(cwd)).to_string();
    [
        "app-server",
        "--stdio",
        "-c",
        "sandbox_mode=\"workspace-write\"",
        "-c",
        "approval_policy=\"never\"",
        "-c",
        "sandbox_workspace_write.network_access=false",
        "-c",
    ]
    .iter()
    .map(|argument| (*argument).to_owned())
    .chain([format!("sandbox_workspace_write.writable_roots=[{git}]")])
    .collect()
}

fn git_dir(cwd: &str) -> String {
    format!("{}/.git", cwd.trim_end_matches('/'))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stage {
    Initialize,
    Thread,
    Turn,
    Running,
    Done,
}

/// Token counts of the thread, as Codex reports them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Tokens {
    input: u64,
    output: u64,
}

impl Tokens {
    fn of(breakdown: &Value) -> Self {
        Self {
            input: breakdown["inputTokens"].as_u64().unwrap_or(0),
            output: breakdown["outputTokens"].as_u64().unwrap_or(0),
        }
    }
}

/// One turn's conversation with Codex: what to send next, and what the
/// notifications mean. It does no I/O.
pub struct CodexDriver {
    turn: CodexTurn,
    stage: Stage,
    thread: Option<String>,
    turn_id: Option<String>,
    /// The tool calls already announced, so a completed item is not
    /// announced twice.
    tools: HashSet<String>,
    /// The thread's tokens before this turn, and its latest count.
    tokens_before: Option<Tokens>,
    tokens: Option<Tokens>,
    /// The latest snapshot of each of the account's limits.
    rate_limits: HashMap<String, Value>,
    last_message: Option<String>,
    last_error: Option<String>,
    limit_reported: bool,
}

impl CodexDriver {
    pub fn new(turn: CodexTurn) -> Self {
        Self {
            turn,
            stage: Stage::Initialize,
            thread: None,
            turn_id: None,
            tools: HashSet::new(),
            tokens_before: None,
            tokens: None,
            rate_limits: HashMap::new(),
            last_message: None,
            last_error: None,
            limit_reported: false,
        }
    }

    fn thread_request(&self) -> Value {
        let mut params = Map::new();
        params.insert("cwd".into(), json!(self.turn.cwd));
        params.insert("approvalPolicy".into(), json!("never"));
        if self.turn.read_only {
            params.insert("sandbox".into(), json!("read-only"));
            params.insert("ephemeral".into(), json!(true));
        } else {
            params.insert("sandbox".into(), json!("workspace-write"));
        }
        params.insert(
            "developerInstructions".into(),
            json!(self.turn.instructions),
        );
        if let Some(model) = &self.turn.model {
            params.insert("model".into(), json!(model));
        }
        let method = match &self.turn.resume {
            Some(thread) => {
                params.insert("threadId".into(), json!(thread));
                params.insert("excludeTurns".into(), json!(true));
                "thread/resume"
            }
            None => "thread/start",
        };
        json!({"id": THREAD, "method": method, "params": params})
    }

    fn turn_request(&self, thread: &str) -> Value {
        let mut params = Map::new();
        params.insert("threadId".into(), json!(thread));
        params.insert(
            "input".into(),
            json!([{"type": "text", "text": self.turn.prompt, "text_elements": []}]),
        );
        params.insert("cwd".into(), json!(self.turn.cwd));
        params.insert("approvalPolicy".into(), json!("never"));
        let sandbox = if self.turn.read_only {
            json!({"type": "readOnly", "networkAccess": false})
        } else {
            json!({
                "type": "workspaceWrite",
                "writableRoots": [git_dir(&self.turn.cwd)],
                "networkAccess": false,
            })
        };
        params.insert("sandboxPolicy".into(), sandbox);
        if let Some(model) = &self.turn.model {
            params.insert("model".into(), json!(model));
        }
        json!({"id": TURN, "method": "turn/start", "params": params})
    }

    /// The turn cannot go on: it ends as failed.
    fn fail(&mut self, reason: String) -> Reaction {
        self.stage = Stage::Done;
        Reaction {
            send: Vec::new(),
            parsed: vec![Parsed::Finished {
                ok: false,
                summary: Some(reason),
                limit: None,
            }],
        }
    }

    fn response(&mut self, id: &str, message: &Value) -> Reaction {
        let error = message.get("error").map(|error| {
            error["message"]
                .as_str()
                .unwrap_or("no reason given")
                .to_owned()
        });
        match (self.stage, id) {
            (Stage::Initialize, INITIALIZE) => match error {
                Some(error) => self.fail(format!("Codex refused to start: {error}")),
                None => {
                    self.stage = Stage::Thread;
                    Reaction {
                        send: vec![
                            json!({"method": "initialized"}).to_string(),
                            self.thread_request().to_string(),
                        ],
                        parsed: Vec::new(),
                    }
                }
            },
            (Stage::Thread, THREAD) => match error {
                // A thread Codex no longer has (deleted, another CODEX_HOME):
                // the session goes on in a new one.
                Some(error) if self.turn.resume.is_some() => {
                    tracing::warn!(%error, "the Codex thread could not be resumed: starting a new one");
                    self.turn.resume = None;
                    Reaction {
                        send: vec![self.thread_request().to_string()],
                        parsed: Vec::new(),
                    }
                }
                Some(error) => self.fail(format!("Codex refused to open a thread: {error}")),
                None => self.thread_opened(&message["result"]),
            },
            (Stage::Turn, TURN) => match error {
                Some(error) => self.fail(format!("Codex refused the turn: {error}")),
                None => {
                    self.stage = Stage::Running;
                    if let Some(id) = message["result"]["turn"]["id"].as_str() {
                        self.turn_id = Some(id.to_owned());
                    }
                    Reaction::default()
                }
            },
            _ => {
                if let Some(error) = error {
                    tracing::warn!(id, %error, "Codex refused a request");
                }
                Reaction::default()
            }
        }
    }

    fn thread_opened(&mut self, result: &Value) -> Reaction {
        let sandbox = &result["sandbox"];
        let applied = if self.turn.read_only {
            // Codex may leave out a closed network, its default.
            sandbox["type"] == "readOnly" && sandbox["networkAccess"] != true
        } else {
            sandbox["type"] == "workspaceWrite" && sandbox["networkAccess"] == false
        };
        if result["approvalPolicy"] != "never" || !applied {
            return self.fail(format!(
                "Codex did not apply the runner's sandbox (approval policy {}, sandbox {})",
                result["approvalPolicy"], sandbox
            ));
        }
        let Some(thread) = result["thread"]["id"].as_str().map(str::to_owned) else {
            return self.fail("Codex opened a thread without an id".to_owned());
        };
        self.stage = Stage::Turn;
        let request = self.turn_request(&thread);
        self.thread = Some(thread.clone());
        Reaction {
            send: vec![request.to_string()],
            parsed: vec![Parsed::Started {
                cli_session_id: thread,
            }],
        }
    }

    /// A request from Codex. With `approval_policy="never"` none should
    /// come; any that does is refused at once, never left waiting.
    fn refuse(method: &str, id: &Value) -> String {
        let result = match method {
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                json!({"decision": "decline"})
            }
            "execCommandApproval" | "applyPatchApproval" => json!({"decision": "denied"}),
            "item/permissions/requestApproval" => json!({"permissions": {}, "scope": "turn"}),
            "item/tool/requestUserInput" => json!({"answers": {}}),
            "mcpServer/elicitation/request" => json!({"action": "decline", "content": null}),
            "item/tool/call" => json!({
                "success": false,
                "contentItems": [{"type": "inputText", "text": "This tool is not available on this runner."}],
            }),
            _ => {
                return json!({
                    "id": id,
                    "error": {"code": -32601, "message": format!("{method} is not supported by this runner")},
                })
                .to_string();
            }
        };
        json!({"id": id, "result": result}).to_string()
    }

    fn notification(&mut self, method: &str, params: &Value) -> Vec<Parsed> {
        if method == "account/rateLimits/updated" {
            let snapshot = &params["rateLimits"];
            let key = snapshot["limitId"].as_str().unwrap_or_default().to_owned();
            self.rate_limits.insert(key, snapshot.clone());
            return Vec::new();
        }
        // Only this thread's notifications, once it is open.
        match (&self.thread, params["threadId"].as_str()) {
            (Some(thread), Some(of)) if thread == of => {}
            _ => return Vec::new(),
        }
        if let (Some(turn), Some(of)) = (&self.turn_id, params["turnId"].as_str())
            && turn != of
        {
            return Vec::new();
        }
        match method {
            "turn/started" => {
                if self.turn_id.is_none() {
                    self.turn_id = params["turn"]["id"].as_str().map(str::to_owned);
                }
                Vec::new()
            }
            "item/agentMessage/delta" => text(&params["delta"])
                .map(|text| Parsed::Event(TurnEventKind::Delta { text }))
                .into_iter()
                .collect(),
            "item/started" => self.item(&params["item"], false),
            "item/completed" => self.item(&params["item"], true),
            "thread/tokenUsage/updated" => {
                let usage = &params["tokenUsage"];
                let (total, last) = (Tokens::of(&usage["total"]), Tokens::of(&usage["last"]));
                if self.tokens_before.is_none() {
                    self.tokens_before = Some(Tokens {
                        input: total.input.saturating_sub(last.input),
                        output: total.output.saturating_sub(last.output),
                    });
                }
                self.tokens = Some(total);
                Vec::new()
            }
            "error" => {
                let error = &params["error"];
                // Codex retries this one itself: the turn goes on.
                if params["willRetry"] == true {
                    return Vec::new();
                }
                self.last_error = error["message"].as_str().map(str::to_owned);
                match self.limit(error) {
                    Some(kind) if !self.limit_reported => {
                        self.limit_reported = true;
                        vec![Parsed::Limited {
                            kind,
                            resets_at: self.resets_at(kind),
                        }]
                    }
                    _ => Vec::new(),
                }
            }
            "turn/completed" => self.completed(&params["turn"]),
            _ => Vec::new(),
        }
    }

    fn item(&mut self, item: &Value, completed: bool) -> Vec<Parsed> {
        let id = item["id"].as_str().unwrap_or_default().to_owned();
        let call = match item["type"].as_str() {
            Some("agentMessage") if completed => {
                let message = text(&item["text"]);
                self.last_message.clone_from(&message);
                return message
                    .map(|text| Parsed::Event(TurnEventKind::Text { text }))
                    .into_iter()
                    .collect();
            }
            Some("reasoning") if completed => {
                let summary = item["summary"]
                    .as_array()
                    .map(|parts| {
                        parts
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join("\n")
                    })
                    .unwrap_or_default();
                return text(&Value::String(summary))
                    .map(|text| Parsed::Event(TurnEventKind::Thinking { text }))
                    .into_iter()
                    .collect();
            }
            Some("commandExecution") => Call {
                name: "shell".to_owned(),
                input: json!({"command": item["command"]}),
                ok: item["status"] == "completed" && item["exitCode"].as_i64() == Some(0),
                output: item["aggregatedOutput"]
                    .as_str()
                    .unwrap_or_default()
                    .to_owned(),
            },
            Some("fileChange") => {
                let changes: Vec<Value> = item["changes"]
                    .as_array()
                    .map(|changes| {
                        changes
                            .iter()
                            .map(|change| json!({"path": change["path"], "kind": change["kind"]["type"]}))
                            .collect()
                    })
                    .unwrap_or_default();
                let paths: Vec<&str> = changes
                    .iter()
                    .filter_map(|change| change["path"].as_str())
                    .collect();
                Call {
                    name: "file_change".to_owned(),
                    output: paths.join("\n"),
                    input: json!({"changes": changes}),
                    ok: item["status"] == "completed",
                }
            }
            Some("mcpToolCall") => {
                let failed = !item["error"].is_null();
                Call {
                    name: format!(
                        "mcp:{}.{}",
                        item["server"].as_str().unwrap_or("unknown"),
                        item["tool"].as_str().unwrap_or("unknown")
                    ),
                    input: item["arguments"].clone(),
                    ok: item["status"] == "completed" && !failed,
                    output: if failed {
                        item["error"]["message"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned()
                    } else {
                        content_text(&item["result"]["content"])
                    },
                }
            }
            _ => return Vec::new(),
        };
        let mut parsed = Vec::new();
        if self.tools.insert(id.clone()) {
            parsed.push(Parsed::Event(TurnEventKind::ToolUse {
                id: id.clone(),
                name: call.name,
                input: call.input,
            }));
        }
        if completed {
            parsed.push(Parsed::Event(TurnEventKind::ToolResult {
                id,
                ok: call.ok,
                output: truncate(&call.output, OUTPUT_MAX_CHARS),
            }));
        }
        parsed
    }

    fn completed(&mut self, turn: &Value) -> Vec<Parsed> {
        self.stage = Stage::Done;
        let mut parsed = Vec::new();
        if let Some(total) = self.tokens {
            let before = self.tokens_before.unwrap_or_default();
            parsed.push(Parsed::Event(TurnEventKind::Usage {
                input_tokens: total.input.saturating_sub(before.input),
                output_tokens: total.output.saturating_sub(before.output),
                cost_usd: None,
            }));
        }
        let ok = turn["status"] == "completed";
        let error = &turn["error"];
        let limit = if ok || self.limit_reported {
            None
        } else {
            self.limit(error)
        };
        let summary = if ok {
            self.last_message.clone()
        } else {
            error["message"]
                .as_str()
                .map(str::to_owned)
                .or_else(|| self.last_error.clone())
                .or_else(|| {
                    Some(format!(
                        "the Codex turn ended as {}",
                        turn["status"].as_str().unwrap_or("unknown")
                    ))
                })
        };
        parsed.push(Parsed::Finished { ok, summary, limit });
        parsed
    }

    /// The provider's limit behind a turn error, if that is what it is.
    fn limit(&self, error: &Value) -> Option<LimitKind> {
        let info = &error["codexErrorInfo"];
        match info.as_str() {
            Some("usageLimitExceeded") => {
                let credits = self.rate_limits.values().any(|snapshot| {
                    snapshot["rateLimitReachedType"]
                        .as_str()
                        .is_some_and(|reached| reached.ends_with("credits_depleted"))
                });
                Some(if credits {
                    LimitKind::Credits
                } else {
                    LimitKind::Quota
                })
            }
            Some("rateLimitExceeded") => Some(LimitKind::Rate),
            Some("unauthorized") => Some(LimitKind::Auth),
            _ => None,
        }
    }

    /// When a spent quota comes back: the latest reset of the full windows.
    fn resets_at(&self, kind: LimitKind) -> Option<chrono::DateTime<chrono::Utc>> {
        if kind != LimitKind::Quota {
            return None;
        }
        self.rate_limits
            .values()
            .flat_map(|snapshot| [&snapshot["primary"], &snapshot["secondary"]])
            .filter(|window| {
                window["usedPercent"]
                    .as_f64()
                    .is_some_and(|used| used >= 100.0)
            })
            .filter_map(|window| window["resetsAt"].as_i64())
            .max()
            .and_then(|secs| DateTime::from_timestamp(secs, 0))
    }
}

struct Call {
    name: String,
    input: Value,
    ok: bool,
    output: String,
}

impl Driver for CodexDriver {
    fn name(&self) -> &'static str {
        "Codex"
    }

    fn opening(&mut self) -> Vec<String> {
        vec![
            json!({
                "id": INITIALIZE,
                "method": "initialize",
                "params": {
                    "clientInfo": {"name": "matos_runner", "version": env!("CARGO_PKG_VERSION")},
                    "capabilities": {"experimentalApi": false},
                },
            })
            .to_string(),
        ]
    }

    fn line(&mut self, line: &Value) -> Reaction {
        let method = line["method"].as_str();
        match (method, line.get("id")) {
            (Some(method), Some(id)) => {
                tracing::warn!(method, "Codex asked for something the runner refuses");
                Reaction {
                    send: vec![Self::refuse(method, id)],
                    parsed: Vec::new(),
                }
            }
            (None, Some(id)) => self.response(id.as_str().unwrap_or_default(), line),
            (Some(method), None) if self.stage != Stage::Done => Reaction {
                send: Vec::new(),
                parsed: self.notification(method, &line["params"]),
            },
            _ => Reaction::default(),
        }
    }

    fn interrupt(&mut self) -> Vec<String> {
        match (&self.thread, &self.turn_id, self.stage) {
            (Some(thread), Some(turn), Stage::Running) => vec![
                json!({
                    "id": INTERRUPT,
                    "method": "turn/interrupt",
                    "params": {"threadId": thread, "turnId": turn},
                })
                .to_string(),
            ],
            _ => Vec::new(),
        }
    }
}

fn text(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// An MCP result's content blocks, as text.
fn content_text(content: &Value) -> String {
    match content.as_array() {
        Some(blocks) => blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CWD: &str = "/home/runner/sessions/s-1/repo";
    const THREAD_ID: &str = "019a47db-edb2-7f52-927a-a4412e42aa4d";
    const TURN_ID: &str = "019a47db-f000-7000-8000-000000000001";

    fn turn(resume: Option<&str>, model: Option<&str>) -> CodexTurn {
        CodexTurn {
            cwd: CWD.into(),
            model: model.map(str::to_owned),
            instructions: "Commit on the branch.".into(),
            prompt: "Ajoute un test".into(),
            resume: resume.map(str::to_owned),
            read_only: false,
        }
    }

    fn sent(reaction: &Reaction) -> Vec<Value> {
        reaction
            .send
            .iter()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// A thread response as codex-cli 0.174.0 sends it.
    fn thread_result(id: &str) -> Value {
        json!({"id": THREAD, "result": {
            "thread": {"id": id, "cwd": CWD, "ephemeral": false, "turns": []},
            "model": "gpt-6.1-sol", "modelProvider": "openai", "cwd": CWD,
            "approvalPolicy": "never", "approvalsReviewer": "user",
            "sandbox": {"type": "workspaceWrite", "writableRoots": [format!("{CWD}/.git")],
                        "networkAccess": false, "excludeTmpdirEnvVar": false, "excludeSlashTmp": false},
        }})
    }

    /// A driver past the handshake, its turn running.
    fn running() -> CodexDriver {
        let mut driver = CodexDriver::new(turn(None, None));
        driver.opening();
        driver.line(&json!({"id": INITIALIZE, "result": {"userAgent": "matos_runner/0.174.0"}}));
        driver.line(&thread_result(THREAD_ID));
        driver.line(&json!({"id": TURN, "result": {"turn": {"id": TURN_ID, "items": [], "status": "inProgress"}}}));
        driver
    }

    fn notification(method: &str, mut params: Value) -> Value {
        params["threadId"] = json!(THREAD_ID);
        params["turnId"] = json!(TURN_ID);
        json!({"method": method, "params": params, "emittedAtMs": 1_796_501_926_424_u64})
    }

    fn parsed(driver: &mut CodexDriver, line: &Value) -> Vec<Parsed> {
        driver.line(line).parsed
    }

    #[test]
    fn the_server_runs_sandboxed_without_network_nor_approvals() {
        let arguments = arguments(CWD, false);
        assert_eq!(arguments[..2], ["app-server", "--stdio"]);
        for setting in [
            "sandbox_mode=\"workspace-write\"",
            "approval_policy=\"never\"",
            "sandbox_workspace_write.network_access=false",
            "sandbox_workspace_write.writable_roots=[\"/home/runner/sessions/s-1/repo/.git\"]",
        ] {
            assert!(
                arguments.windows(2).any(|w| w == ["-c", setting]),
                "{setting} missing from {arguments:?}"
            );
        }
    }

    #[test]
    fn a_path_is_quoted_as_a_toml_string() {
        let arguments = arguments("/tmp/a \"b\"", false);
        assert_eq!(
            arguments.last().unwrap(),
            "sandbox_workspace_write.writable_roots=[\"/tmp/a \\\"b\\\"/.git\"]"
        );
    }

    #[test]
    fn a_first_turn_starts_a_thread_with_the_runners_instructions() {
        let mut driver = CodexDriver::new(turn(None, Some("gpt-6.1-sol")));
        let opening: Value = serde_json::from_str(&driver.opening()[0]).unwrap();
        assert_eq!(opening["method"], "initialize");
        assert_eq!(opening["params"]["clientInfo"]["name"], "matos_runner");
        assert!(opening.get("jsonrpc").is_none());

        let reaction = driver.line(&json!({"id": INITIALIZE, "result": {}}));
        let [initialized, thread] = sent(&reaction).try_into().unwrap();
        assert_eq!(initialized, json!({"method": "initialized"}));
        assert_eq!(thread["method"], "thread/start");
        assert_eq!(
            thread["params"],
            json!({
                "cwd": CWD,
                "approvalPolicy": "never",
                "sandbox": "workspace-write",
                "developerInstructions": "Commit on the branch.",
                "model": "gpt-6.1-sol",
            })
        );
    }

    #[test]
    fn a_next_turn_resumes_its_thread() {
        let mut driver = CodexDriver::new(turn(Some(THREAD_ID), None));
        driver.opening();
        let [_, thread] = sent(&driver.line(&json!({"id": INITIALIZE, "result": {}})))
            .try_into()
            .unwrap();
        assert_eq!(thread["method"], "thread/resume");
        assert_eq!(thread["params"]["threadId"], THREAD_ID);
        assert_eq!(thread["params"]["approvalPolicy"], "never");
        assert_eq!(thread["params"]["sandbox"], "workspace-write");
        assert!(thread["params"].get("model").is_none());
    }

    #[test]
    fn an_open_thread_names_the_session_and_starts_the_turn_in_the_sandbox() {
        let mut driver = CodexDriver::new(turn(None, None));
        driver.opening();
        driver.line(&json!({"id": INITIALIZE, "result": {}}));
        let reaction = driver.line(&thread_result(THREAD_ID));
        assert_eq!(
            reaction.parsed,
            [Parsed::Started {
                cli_session_id: THREAD_ID.into()
            }]
        );
        let [turn] = sent(&reaction).try_into().unwrap();
        assert_eq!(turn["method"], "turn/start");
        assert_eq!(turn["params"]["threadId"], THREAD_ID);
        assert_eq!(
            turn["params"]["input"],
            json!([{"type": "text", "text": "Ajoute un test", "text_elements": []}])
        );
        assert_eq!(turn["params"]["approvalPolicy"], "never");
        assert_eq!(
            turn["params"]["sandboxPolicy"],
            json!({"type": "workspaceWrite", "writableRoots": [format!("{CWD}/.git")], "networkAccess": false})
        );
    }

    #[test]
    fn a_reviewer_reads_only_in_a_thread_codex_does_not_keep() {
        let arguments = arguments(CWD, true);
        assert!(
            arguments
                .windows(2)
                .any(|w| w == ["-c", "sandbox_mode=\"read-only\""])
        );
        assert!(!arguments.iter().any(|a| a.contains("workspace")));
        let mut review = turn(None, None);
        review.read_only = true;
        let mut driver = CodexDriver::new(review);
        driver.opening();
        let [_, thread] = sent(&driver.line(&json!({"id": INITIALIZE, "result": {}})))
            .try_into()
            .unwrap();
        assert_eq!(thread["method"], "thread/start");
        assert_eq!(thread["params"]["sandbox"], "read-only");
        assert_eq!(thread["params"]["ephemeral"], true);
        assert_eq!(thread["params"]["approvalPolicy"], "never");

        let mut writable = thread_result(THREAD_ID);
        let mut refused = CodexDriver::new(turn(None, None));
        refused.turn.read_only = true;
        refused.opening();
        refused.line(&json!({"id": INITIALIZE, "result": {}}));
        assert!(
            matches!(
                refused.line(&writable).parsed.as_slice(),
                [Parsed::Finished { ok: false, .. }]
            ),
            "a writable thread is refused to a reviewer"
        );

        writable["result"]["sandbox"] = json!({"type": "readOnly", "networkAccess": false});
        let [turn] = sent(&driver.line(&writable)).try_into().unwrap();
        assert_eq!(turn["method"], "turn/start");
        assert_eq!(
            turn["params"]["sandboxPolicy"],
            json!({"type": "readOnly", "networkAccess": false})
        );
    }

    #[test]
    fn a_thread_without_the_sandbox_fails_the_turn() {
        let mut driver = CodexDriver::new(turn(None, None));
        driver.opening();
        driver.line(&json!({"id": INITIALIZE, "result": {}}));
        let mut result = thread_result(THREAD_ID);
        result["result"]["sandbox"] = json!({"type": "dangerFullAccess"});
        let reaction = driver.line(&result);
        assert!(reaction.send.is_empty());
        assert!(matches!(
            reaction.parsed.as_slice(),
            [Parsed::Finished { ok: false, .. }]
        ));
    }

    #[test]
    fn a_lost_thread_gives_way_to_a_new_one() {
        let mut driver = CodexDriver::new(turn(Some(THREAD_ID), None));
        driver.opening();
        driver.line(&json!({"id": INITIALIZE, "result": {}}));
        let reaction = driver.line(&json!({"id": THREAD, "error": {
            "code": -32600, "message": format!("no rollout found for thread id {THREAD_ID}"),
        }}));
        let [thread] = sent(&reaction).try_into().unwrap();
        assert_eq!(thread["method"], "thread/start");
        assert!(thread["params"].get("threadId").is_none());
    }

    #[test]
    fn a_refused_turn_fails_with_codexs_reason() {
        let mut driver = CodexDriver::new(turn(None, None));
        driver.opening();
        driver.line(&json!({"id": INITIALIZE, "result": {}}));
        driver.line(&thread_result(THREAD_ID));
        let parsed = parsed(
            &mut driver,
            &json!({"id": TURN, "error": {"code": -32600, "message": "model not found"}}),
        );
        assert_eq!(
            parsed,
            [Parsed::Finished {
                ok: false,
                summary: Some("Codex refused the turn: model not found".into()),
                limit: None,
            }]
        );
    }

    #[test]
    fn requests_from_codex_are_refused_at_once() {
        let mut driver = running();
        let refusal = |driver: &mut CodexDriver, id: Value, method: &str| {
            let reaction = driver.line(&json!({"id": id, "method": method, "params": {
                "threadId": THREAD_ID, "turnId": TURN_ID, "itemId": "item_1", "startedAtMs": 0,
            }}));
            assert!(reaction.parsed.is_empty());
            let [answer] = sent(&reaction).try_into().unwrap();
            answer
        };
        assert_eq!(
            refusal(
                &mut driver,
                json!(7),
                "item/commandExecution/requestApproval"
            ),
            json!({"id": 7, "result": {"decision": "decline"}})
        );
        assert_eq!(
            refusal(&mut driver, json!("a"), "item/fileChange/requestApproval"),
            json!({"id": "a", "result": {"decision": "decline"}})
        );
        assert_eq!(
            refusal(&mut driver, json!(8), "execCommandApproval"),
            json!({"id": 8, "result": {"decision": "denied"}})
        );
        assert_eq!(
            refusal(&mut driver, json!(9), "item/permissions/requestApproval"),
            json!({"id": 9, "result": {"permissions": {}, "scope": "turn"}})
        );
        assert_eq!(
            refusal(&mut driver, json!(10), "item/tool/requestUserInput"),
            json!({"id": 10, "result": {"answers": {}}})
        );
        assert_eq!(
            refusal(&mut driver, json!(11), "mcpServer/elicitation/request")["result"]["action"],
            "decline"
        );
        assert_eq!(
            refusal(&mut driver, json!(12), "item/tool/call")["result"]["success"],
            false
        );
        let unknown = refusal(&mut driver, json!(13), "account/chatgptAuthTokens/refresh");
        assert_eq!(unknown["error"]["code"], -32601);
    }

    #[test]
    fn deltas_and_messages_become_text() {
        let mut driver = running();
        assert_eq!(
            parsed(
                &mut driver,
                &notification(
                    "item/agentMessage/delta",
                    json!({"itemId": "msg_1", "delta": "Je "})
                )
            ),
            [Parsed::Event(TurnEventKind::Delta { text: "Je ".into() })]
        );
        let message = json!({"type": "agentMessage", "id": "msg_1", "text": "Je lance les tests.", "phase": null});
        assert!(
            parsed(
                &mut driver,
                &notification("item/started", json!({"item": message, "startedAtMs": 1}))
            )
            .is_empty()
        );
        assert_eq!(
            parsed(
                &mut driver,
                &notification(
                    "item/completed",
                    json!({"item": message, "completedAtMs": 2})
                )
            ),
            [Parsed::Event(TurnEventKind::Text {
                text: "Je lance les tests.".into()
            })]
        );
        let reasoning = json!({"type": "reasoning", "id": "rs_1", "summary": ["Je regarde", "le parser"], "content": []});
        assert_eq!(
            parsed(
                &mut driver,
                &notification(
                    "item/completed",
                    json!({"item": reasoning, "completedAtMs": 2})
                )
            ),
            [Parsed::Event(TurnEventKind::Thinking {
                text: "Je regarde\nle parser".into()
            })]
        );
    }

    #[test]
    fn a_command_is_a_shell_call_and_its_result() {
        let mut driver = running();
        let mut command = json!({
            "type": "commandExecution", "id": "call_1", "command": "cargo test",
            "commandActions": [], "cwd": CWD, "source": "agent",
            "status": "inProgress", "exitCode": null, "aggregatedOutput": null,
        });
        assert_eq!(
            parsed(
                &mut driver,
                &notification("item/started", json!({"item": command, "startedAtMs": 1}))
            ),
            [Parsed::Event(TurnEventKind::ToolUse {
                id: "call_1".into(),
                name: "shell".into(),
                input: json!({"command": "cargo test"}),
            })]
        );
        command["status"] = json!("failed");
        command["exitCode"] = json!(101);
        command["aggregatedOutput"] = json!("test failed");
        assert_eq!(
            parsed(
                &mut driver,
                &notification(
                    "item/completed",
                    json!({"item": command, "completedAtMs": 2})
                )
            ),
            [Parsed::Event(TurnEventKind::ToolResult {
                id: "call_1".into(),
                ok: false,
                output: "test failed".into(),
            })]
        );
    }

    #[test]
    fn a_file_change_seen_only_completed_is_announced_then_closed() {
        let mut driver = running();
        let change = json!({
            "type": "fileChange", "id": "patch_1", "status": "completed",
            "changes": [
                {"path": "src/lib.rs", "kind": {"type": "update", "move_path": null}, "diff": "@@"},
                {"path": "src/new.rs", "kind": {"type": "add"}, "diff": "+"},
            ],
        });
        assert_eq!(
            parsed(
                &mut driver,
                &notification(
                    "item/completed",
                    json!({"item": change, "completedAtMs": 2})
                )
            ),
            [
                Parsed::Event(TurnEventKind::ToolUse {
                    id: "patch_1".into(),
                    name: "file_change".into(),
                    input: json!({"changes": [
                        {"path": "src/lib.rs", "kind": "update"},
                        {"path": "src/new.rs", "kind": "add"},
                    ]}),
                }),
                Parsed::Event(TurnEventKind::ToolResult {
                    id: "patch_1".into(),
                    ok: true,
                    output: "src/lib.rs\nsrc/new.rs".into(),
                }),
            ]
        );
    }

    #[test]
    fn another_threads_notifications_are_ignored() {
        let mut driver = running();
        let mut delta = notification(
            "item/agentMessage/delta",
            json!({"itemId": "m", "delta": "x"}),
        );
        delta["params"]["threadId"] = json!("another");
        assert!(parsed(&mut driver, &delta).is_empty());
    }

    #[test]
    fn a_completed_turn_ends_with_its_usage_and_last_message() {
        let mut driver = running();
        let usage = |total_in: u64, total_out: u64, last_in: u64, last_out: u64| {
            notification(
                "thread/tokenUsage/updated",
                json!({"tokenUsage": {
                    "total": {"inputTokens": total_in, "outputTokens": total_out, "cachedInputTokens": 0, "reasoningOutputTokens": 0, "totalTokens": total_in + total_out},
                    "last": {"inputTokens": last_in, "outputTokens": last_out, "cachedInputTokens": 0, "reasoningOutputTokens": 0, "totalTokens": last_in + last_out},
                    "modelContextWindow": 272_000,
                }}),
            )
        };
        // The thread had 1000 in and 100 out before this turn.
        assert!(parsed(&mut driver, &usage(1500, 140, 500, 40)).is_empty());
        assert!(parsed(&mut driver, &usage(2300, 200, 800, 60)).is_empty());
        parsed(
            &mut driver,
            &notification(
                "item/completed",
                json!({"item": {"type": "agentMessage", "id": "m", "text": "C'est fait."}, "completedAtMs": 3}),
            ),
        );
        let completed = notification(
            "turn/completed",
            json!({"turn": {"id": TURN_ID, "items": [], "status": "completed", "error": null}}),
        );
        assert_eq!(
            parsed(&mut driver, &completed),
            [
                Parsed::Event(TurnEventKind::Usage {
                    input_tokens: 1300,
                    output_tokens: 100,
                    cost_usd: None,
                }),
                Parsed::Finished {
                    ok: true,
                    summary: Some("C'est fait.".into()),
                    limit: None,
                },
            ]
        );
    }

    #[test]
    fn a_retried_error_goes_on_and_a_spent_quota_is_reported_once() {
        let mut driver = running();
        let retried = notification(
            "error",
            json!({"willRetry": true, "error": {"message": "stream disconnected", "codexErrorInfo": {"responseStreamDisconnected": {"httpStatusCode": null}}}}),
        );
        assert!(parsed(&mut driver, &retried).is_empty());
        let snapshot = json!({"method": "account/rateLimits/updated", "params": {"rateLimits": {
            "limitId": "codex", "limitName": null,
            "primary": {"usedPercent": 100, "windowDurationMins": 300, "resetsAt": 1_796_510_000},
            "secondary": {"usedPercent": 40, "windowDurationMins": 10080, "resetsAt": 1_797_000_000},
            "rateLimitReachedType": "rate_limit_reached",
        }}});
        assert!(parsed(&mut driver, &snapshot).is_empty());
        let spent = json!({"willRetry": false, "error": {"message": "You've hit your usage limit.", "codexErrorInfo": "usageLimitExceeded"}});
        assert_eq!(
            parsed(&mut driver, &notification("error", spent.clone())),
            [Parsed::Limited {
                kind: LimitKind::Quota,
                resets_at: DateTime::from_timestamp(1_796_510_000, 0),
            }]
        );
        assert!(parsed(&mut driver, &notification("error", spent.clone())).is_empty());
        let failed = notification(
            "turn/completed",
            json!({"turn": {"id": TURN_ID, "items": [], "status": "failed", "error": spent["error"]}}),
        );
        assert_eq!(
            parsed(&mut driver, &failed),
            [Parsed::Finished {
                ok: false,
                summary: Some("You've hit your usage limit.".into()),
                limit: None,
            }]
        );
    }

    #[test]
    fn a_failed_turn_tells_its_limit_apart() {
        let limit = |info: Value, reached: Option<&str>| {
            let mut driver = running();
            if let Some(reached) = reached {
                driver.line(
                    &json!({"method": "account/rateLimits/updated", "params": {"rateLimits": {
                        "limitId": "codex", "rateLimitReachedType": reached,
                    }}}),
                );
            }
            let failed = notification(
                "turn/completed",
                json!({"turn": {"id": TURN_ID, "items": [], "status": "failed",
                                "error": {"message": "refused", "codexErrorInfo": info}}}),
            );
            match parsed(&mut driver, &failed).pop() {
                Some(Parsed::Finished { limit, .. }) => limit,
                other => panic!("a finished turn expected, got {other:?}"),
            }
        };
        assert_eq!(
            limit(json!("rateLimitExceeded"), None),
            Some(LimitKind::Rate)
        );
        assert_eq!(limit(json!("unauthorized"), None), Some(LimitKind::Auth));
        assert_eq!(
            limit(
                json!("usageLimitExceeded"),
                Some("workspace_member_credits_depleted")
            ),
            Some(LimitKind::Credits)
        );
        assert_eq!(limit(json!("internalServerError"), None), None);
        assert_eq!(
            limit(
                json!({"httpConnectionFailed": {"httpStatusCode": 502}}),
                None
            ),
            None
        );
    }

    #[test]
    fn a_running_turn_is_interrupted_by_request() {
        let mut driver = CodexDriver::new(turn(None, None));
        assert!(driver.interrupt().is_empty(), "nothing to interrupt yet");
        let mut driver = running();
        let [interrupt] = driver
            .interrupt()
            .iter()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        assert_eq!(interrupt["method"], "turn/interrupt");
        assert_eq!(
            interrupt["params"],
            json!({"threadId": THREAD_ID, "turnId": TURN_ID})
        );
    }
}
