//! One turn, from the job to its last event: accept it, prepare the
//! session's working copy, run the CLI there, publish what it does, and
//! report the commits it left on the session branch.

use std::{path::PathBuf, process::Stdio, sync::Arc, time::Duration};

use matos_runner_protocol::{
    Harness, LimitKind, Outcome, RunnerEvent, RunnerId, SessionStarted, TurnAccepted, TurnEvent,
    TurnEventKind, TurnFinished, TurnLimited, TurnStart,
};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    sync::watch,
};

use crate::{
    bus::Bus,
    claude::{self, ClaudeTurn, CliSession},
    cli::Parsed,
    process,
    workspace::{self, Sessions},
};

/// Deltas are gathered and sent at most this often: one message per token
/// would flood the bus.
const DELTA_EVERY: Duration = Duration::from_millis(150);
/// A line longer than this is not an event: it is dropped.
const LINE_MAX_BYTES: usize = 1 << 20;
/// The end of stderr kept to explain a CLI that died without a result.
const STDERR_TAIL_BYTES: usize = 4_096;
/// Where the runner records the CLI session of a session, so the next turn
/// resumes it even when matos does not send it back.
const CLI_SESSION_FILE: &str = "cli-session";

/// What every turn needs from the runner.
pub struct Context {
    pub runner: RunnerId,
    pub bus: Bus,
    pub sessions: Sessions,
    pub claude: PathBuf,
}

/// Standing instructions for every turn, before matos's own.
const RUNNER_INSTRUCTIONS: &str = "You work in a git repository, on the branch the runner prepared for this session. \
Commit your work on this branch with clear messages, following the repository's conventions. \
Do not push, do not switch branches, and do not rewrite commits that are already there.";

pub async fn run(context: Arc<Context>, start: TurnStart, cancel: watch::Receiver<bool>) {
    let publisher = Publisher {
        context: Arc::clone(&context),
        start: start.clone(),
        seq: 0,
    };
    publisher
        .publish(RunnerEvent::TurnAccepted(TurnAccepted {
            run_id: start.run_id,
            session_id: start.session_id,
            runner_id: context.runner.clone(),
        }))
        .await;
    let finished = match start.harness {
        Harness::Claude => run_claude(&context, &start, publisher, cancel).await,
        Harness::Codex => Finish::failed("this runner does not drive Codex yet"),
    };
    let event = TurnFinished {
        run_id: start.run_id,
        session_id: start.session_id,
        outcome: finished.outcome,
        summary: finished.summary,
        head: finished.head,
        commits: finished.commits,
    };
    if let Err(error) = context
        .bus
        .publish(RunnerEvent::TurnFinished(event), &context.runner)
        .await
    {
        tracing::error!(%error, run_id = %start.run_id, "the end of the turn could not be published");
    }
}

struct Finish {
    outcome: Outcome,
    summary: Option<String>,
    head: Option<String>,
    commits: Vec<matos_runner_protocol::CommitRef>,
}

impl Finish {
    fn failed(reason: impl Into<String>) -> Self {
        Self {
            outcome: Outcome::Failed,
            summary: Some(reason.into()),
            head: None,
            commits: Vec::new(),
        }
    }
}

struct Publisher {
    context: Arc<Context>,
    start: TurnStart,
    seq: u64,
}

impl Publisher {
    async fn publish(&self, event: RunnerEvent) {
        if let Err(error) = self.context.bus.publish(event, &self.context.runner).await {
            tracing::warn!(%error, run_id = %self.start.run_id, "a turn event was not published");
        }
    }

    async fn event(&mut self, event: TurnEventKind) {
        self.seq += 1;
        self.publish(RunnerEvent::TurnEvent(TurnEvent {
            run_id: self.start.run_id,
            session_id: self.start.session_id,
            seq: self.seq,
            event,
        }))
        .await;
    }
}

async fn run_claude(
    context: &Context,
    start: &TurnStart,
    mut publisher: Publisher,
    mut cancel: watch::Receiver<bool>,
) -> Finish {
    let repository = match context
        .sessions
        .prepare(start.session_id, &start.workspace)
        .await
    {
        Ok(repository) => repository,
        Err(error) => return Finish::failed(format!("preparing the working copy: {error}")),
    };
    let before = workspace::head(&repository).await.ok().flatten();
    let session_file = repository
        .parent()
        .map(|session| session.join(CLI_SESSION_FILE));
    let known = match &session_file {
        Some(file) => tokio::fs::read_to_string(file)
            .await
            .ok()
            .map(|id| id.trim().to_owned()),
        None => None,
    };
    let session = match start.cli_session_id.clone().or(known) {
        Some(id) if !id.is_empty() => CliSession::Resume(id),
        _ => CliSession::New(start.session_id),
    };
    let instructions = match &start.instructions {
        Some(own) => format!("{RUNNER_INSTRUCTIONS}\n\n{own}"),
        None => RUNNER_INSTRUCTIONS.to_owned(),
    };
    let arguments = claude::arguments(&ClaudeTurn {
        session: &session,
        model: start.model.as_deref(),
        instructions: &instructions,
    });

    let mut child = match process::command(&context.claude, &repository)
        .args(&arguments)
        .env("DISABLE_AUTOUPDATER", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(error) => return Finish::failed(format!("starting Claude Code: {error}")),
    };
    let (Some(mut stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        process::stop(&mut child).await;
        return Finish::failed("Claude Code's pipes are missing");
    };
    let stderr_tail = tokio::spawn(tail(stderr));
    let mut stdin = match stdin
        .write_all(format!("{}\n", claude::user_message(&start.prompt)).as_bytes())
        .await
    {
        Ok(()) => Some(stdin),
        Err(error) => {
            process::stop(&mut child).await;
            return Finish::failed(format!("sending the prompt to Claude Code: {error}"));
        }
    };

    let mut lines = BufReader::new(stdout).lines();
    let mut deltas = String::new();
    let mut flush = tokio::time::interval(DELTA_EVERY);
    let deadline = tokio::time::sleep(Duration::from_secs(u64::from(start.limits.deadline_secs)));
    tokio::pin!(deadline);
    let mut result: Option<(bool, Option<String>)> = None;
    let mut stopped: Option<Outcome> = None;

    loop {
        tokio::select! {
            line = lines.next_line() => {
                let line = match line {
                    Ok(Some(line)) => line,
                    Ok(None) => break,
                    Err(error) => {
                        tracing::warn!(%error, "reading Claude Code's output");
                        break;
                    }
                };
                if line.len() > LINE_MAX_BYTES {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                for parsed in claude::parse(&value) {
                    match parsed {
                        Parsed::Started { cli_session_id } => {
                            if let Some(file) = &session_file
                                && let Err(error) = tokio::fs::write(file, &cli_session_id).await
                            {
                                tracing::warn!(%error, "the CLI session could not be recorded");
                            }
                            publisher.publish(RunnerEvent::SessionStarted(SessionStarted {
                                run_id: start.run_id,
                                session_id: start.session_id,
                                harness: Harness::Claude,
                                cli_session_id,
                            })).await;
                        }
                        Parsed::Event(TurnEventKind::Delta { text }) => deltas.push_str(&text),
                        Parsed::Event(event) => {
                            send_deltas(&mut publisher, &mut deltas).await;
                            publisher.event(event).await;
                        }
                        Parsed::Finished { ok, summary, limit } => {
                            if let Some(kind) = limit {
                                limited(&publisher, start, kind, None).await;
                            }
                            result = Some((ok, summary));
                            // Claude ends its turn once stdin is closed.
                            stdin.take();
                        }
                        Parsed::Limited { kind, resets_at } => {
                            limited(&publisher, start, kind, resets_at).await;
                        }
                    }
                }
            }
            _ = flush.tick() => send_deltas(&mut publisher, &mut deltas).await,
            changed = cancel.changed() => {
                if changed.is_err() || *cancel.borrow() {
                    stopped = Some(Outcome::Cancelled);
                    break;
                }
            }
            () = &mut deadline => {
                stopped = Some(Outcome::Failed);
                break;
            }
        }
    }
    send_deltas(&mut publisher, &mut deltas).await;
    drop(stdin);
    // A stopped turn ends at once; otherwise Claude has a moment to exit on
    // its own after its result.
    let exited = stopped.is_none()
        && tokio::time::timeout(Duration::from_secs(10), child.wait())
            .await
            .is_ok();
    if !exited {
        process::stop(&mut child).await;
    }
    let stderr = stderr_tail.await.unwrap_or_default();

    let after = workspace::head(&repository).await.ok().flatten();
    let commits = workspace::commits_since(&repository, before.as_deref())
        .await
        .unwrap_or_default();
    let (outcome, summary) = match (stopped, result) {
        (Some(Outcome::Cancelled), _) => (Outcome::Cancelled, None),
        (Some(_), _) => (
            Outcome::Failed,
            Some(format!(
                "the turn ran longer than {} s and was stopped",
                start.limits.deadline_secs
            )),
        ),
        (None, Some((true, summary))) => (Outcome::Completed, summary),
        (None, Some((false, summary))) => (Outcome::Failed, summary),
        (None, None) => (
            Outcome::Failed,
            Some(if stderr.is_empty() {
                "Claude Code stopped without a result".to_owned()
            } else {
                format!("Claude Code stopped without a result: {stderr}")
            }),
        ),
    };
    Finish {
        outcome,
        summary,
        head: after,
        commits,
    }
}

async fn send_deltas(publisher: &mut Publisher, deltas: &mut String) {
    if !deltas.is_empty() {
        let text = std::mem::take(deltas);
        publisher.event(TurnEventKind::Delta { text }).await;
    }
}

async fn limited(
    publisher: &Publisher,
    start: &TurnStart,
    kind: LimitKind,
    resets_at: Option<chrono::DateTime<chrono::Utc>>,
) {
    publisher
        .publish(RunnerEvent::TurnLimited(TurnLimited {
            run_id: start.run_id,
            session_id: start.session_id,
            kind,
            resets_at,
        }))
        .await;
}

/// The last bytes of a stream, as text.
async fn tail(mut stream: impl tokio::io::AsyncRead + Unpin) -> String {
    let mut kept: Vec<u8> = Vec::new();
    let mut buffer = [0u8; 4096];
    while let Ok(read) = stream.read(&mut buffer).await {
        if read == 0 {
            break;
        }
        kept.extend_from_slice(&buffer[..read]);
        if kept.len() > STDERR_TAIL_BYTES {
            kept.drain(..kept.len() - STDERR_TAIL_BYTES);
        }
    }
    String::from_utf8_lossy(&kept).trim().to_owned()
}
