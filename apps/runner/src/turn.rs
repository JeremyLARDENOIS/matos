//! One turn, from the job to its last event: accept it, prepare the
//! session's working copy, run the CLI there, publish what it does, and
//! report the commits it left on the session branch.

use std::{future::Future, path::PathBuf, process::Stdio, sync::Arc, time::Duration};

use matos_runner_protocol::{
    Harness, LimitKind, Outcome, PushReport, RunnerEvent, RunnerId, SessionIntegrate,
    SessionStarted, TurnAccepted, TurnEvent, TurnEventKind, TurnFinished, TurnLimited, TurnRole,
    TurnStart,
};
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::ChildStdin,
    sync::watch,
};
use uuid::Uuid;

use crate::{
    bus::{Bus, BusError},
    claude::{self, ClaudeDriver, ClaudeTurn, CliSession},
    cli::{Driver, Parsed},
    codex::{self, CodexDriver, CodexTurn},
    process, publish,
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
/// How long a CLI asked to stop its turn has to end it before it is
/// stopped by a signal.
const INTERRUPT_GRACE: Duration = Duration::from_secs(5);

/// Where a turn's events go: the bus, or a test's list.
pub trait Events: Send + Sync + 'static {
    fn publish(
        &self,
        event: RunnerEvent,
        runner: &RunnerId,
    ) -> impl Future<Output = Result<(), BusError>> + Send;
}

impl Events for Bus {
    async fn publish(&self, event: RunnerEvent, runner: &RunnerId) -> Result<(), BusError> {
        Bus::publish(self, event, runner).await
    }
}

/// What every turn needs from the runner.
pub struct Context<E = Bus> {
    pub runner: RunnerId,
    pub bus: E,
    pub sessions: Sessions,
    pub claude: PathBuf,
    pub codex: PathBuf,
    /// GitHub's CLI, signed in on this machine, for pull requests.
    pub gh: PathBuf,
}

/// Standing instructions for every turn, before matos's own.
const RUNNER_INSTRUCTIONS: &str = "You work in a git repository, on the branch the runner prepared for this session. \
Commit your work on this branch with clear messages, following the repository's conventions. \
Do not push, do not switch branches, and do not rewrite commits that are already there.";

/// Standing instructions for a reviewer's turn, before matos's own; `{base}`
/// is where the session branch left its base branch.
const REVIEWER_INSTRUCTIONS: &str = "You are the reviewer of this session's work, not its author. \
The working copy is the author's: do not modify, create or delete any file, do not commit, do not push, \
do not switch branches. Anything you change is thrown away and fails the review. \
Review the committed changes of `git diff {base}...HEAD` (see also `git log {base}..HEAD`) against the task \
in the prompt and its acceptance criteria: correctness, security, tests, and the repository's own conventions. \
Read the files for context and run the tests if useful. Report only real, precise and verifiable problems. \
End your last message with exactly one fenced ```json block, the last of the message, of this form: \
{\"verdict\": \"approved\" or \"changes_requested\", \"summary\": \"one or two sentences\", \
\"objections\": [{\"file\": \"relative/path\", \"line\": 12, \"text\": \"what is wrong and how to check it is fixed\"}], \
\"criteria\": [{\"text\": \"the acceptance criterion\", \"met\": true or false}]}. \
\"approved\" has no objections; \"changes_requested\" has at least one. \"line\" may be null. \
List every acceptance criterion of the task in \"criteria\", marked met only if you checked it.";

/// What a reviewer's working copy must be before its turn.
const DIRTY_REFUSAL: &str = "la copie de travail a des modifications non commitées : la relecture ne porte que sur le travail commité. Demandez à l'agent de les commiter, puis relancez la relecture.";

pub async fn run<E: Events>(
    context: Arc<Context<E>>,
    start: TurnStart,
    cancel: watch::Receiver<bool>,
) {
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
    let finished = run_cli(&context, &start, publisher, cancel).await;
    let event = TurnFinished {
        run_id: start.run_id,
        session_id: start.session_id,
        outcome: finished.outcome,
        summary: finished.summary,
        head: finished.head,
        commits: finished.commits,
        push: finished.push,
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
    push: Option<PushReport>,
}

impl Finish {
    fn failed(reason: impl Into<String>) -> Self {
        Self {
            outcome: Outcome::Failed,
            summary: Some(reason.into()),
            head: None,
            commits: Vec::new(),
            push: None,
        }
    }
}

/// Integrates a session's branch as matos asked, once no turn of the session
/// is running, and reports how it went.
pub async fn integrate<E: Events>(context: Arc<Context<E>>, job: SessionIntegrate) {
    let _session = context.sessions.lock(job.session_id).await;
    let work = context.sessions.repository(job.session_id);
    let integrated = publish::integrate(&work, &job, &context.gh).await;
    tracing::info!(
        integration_id = %job.integration_id,
        session_id = %job.session_id,
        ok = integrated.ok,
        reason = integrated.reason.as_deref().unwrap_or_default(),
        "integration done"
    );
    if let Err(error) = context
        .bus
        .publish(RunnerEvent::SessionIntegrated(integrated), &context.runner)
        .await
    {
        tracing::error!(%error, integration_id = %job.integration_id, "the integration's end could not be published");
    }
}

struct Publisher<E> {
    context: Arc<Context<E>>,
    start: TurnStart,
    seq: u64,
}

impl<E: Events> Publisher<E> {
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

/// The CLI session a session's working copy last ran, and which CLI ran
/// it: a Claude session is never resumed as a Codex thread, nor the other
/// way round.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Recorded {
    harness: Harness,
    id: String,
}

impl Recorded {
    /// `codex:<thread>` or `claude:<session>`; a bare id was written before
    /// the runner drove Codex, so it is Claude's.
    fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let (harness, id) = match text.split_once(':') {
            Some(("claude", id)) => (Harness::Claude, id),
            Some(("codex", id)) => (Harness::Codex, id),
            Some(_) => return None,
            None => (Harness::Claude, text),
        };
        (!id.is_empty()).then(|| Self {
            harness,
            id: id.to_owned(),
        })
    }

    fn format(harness: Harness, id: &str) -> String {
        let harness = match harness {
            Harness::Claude => "claude",
            Harness::Codex => "codex",
        };
        format!("{harness}:{id}")
    }
}

/// The CLI session the turn resumes: the one matos sent, or the one the
/// runner recorded with the same CLI. `None` opens a new one.
fn resumed(start: &TurnStart, recorded: Option<&Recorded>) -> Option<String> {
    let sent = start.cli_session_id.as_deref().filter(|id| !id.is_empty());
    match (sent, recorded) {
        // matos sent back the other CLI's session: it is not this CLI's.
        (Some(id), Some(recorded)) if recorded.id == id && recorded.harness != start.harness => {
            None
        }
        (Some(id), _) => Some(id.to_owned()),
        (None, Some(recorded)) if recorded.harness == start.harness => Some(recorded.id.clone()),
        (None, _) => None,
    }
}

async fn run_cli<E: Events>(
    context: &Context<E>,
    start: &TurnStart,
    mut publisher: Publisher<E>,
    cancel: watch::Receiver<bool>,
) -> Finish {
    let _session = context.sessions.lock(start.session_id).await;
    let review = start.role == TurnRole::Reviewer;
    if review
        && !context
            .sessions
            .repository(start.session_id)
            .join(".git")
            .exists()
    {
        return Finish::failed(
            "la copie de travail de la session n'existe pas sur ce runner : rien à relire",
        );
    }
    let repository = match context
        .sessions
        .prepare(start.session_id, &start.workspace)
        .await
    {
        Ok(repository) => repository,
        Err(error) => return Finish::failed(format!("preparing the working copy: {error}")),
    };
    // Codex wants an absolute working directory.
    let repository = tokio::fs::canonicalize(&repository)
        .await
        .unwrap_or(repository);
    if review {
        match workspace::is_dirty(&repository).await {
            Ok(false) => {}
            Ok(true) => return Finish::failed(DIRTY_REFUSAL),
            Err(error) => return Finish::failed(format!("reading the working copy: {error}")),
        }
    }
    let before = workspace::head(&repository).await.ok().flatten();
    // A reviewer's CLI session is neither resumed nor recorded: the next
    // author's turn resumes the author's.
    let session_file = repository
        .parent()
        .filter(|_| !review)
        .map(|session| session.join(CLI_SESSION_FILE));
    let recorded = match &session_file {
        Some(file) => tokio::fs::read_to_string(file)
            .await
            .ok()
            .and_then(|text| Recorded::parse(&text)),
        None => None,
    };
    let resume = if review {
        None
    } else {
        resumed(start, recorded.as_ref())
    };
    let standing = if review {
        let base = workspace::fork_point(&repository, &start.workspace.base_branch).await;
        REVIEWER_INSTRUCTIONS.replace("{base}", &base)
    } else {
        RUNNER_INSTRUCTIONS.to_owned()
    };
    let instructions = match &start.instructions {
        Some(own) => format!("{standing}\n\n{own}"),
        None => standing,
    };

    let (mut command, driver): (_, Box<dyn Driver>) = match start.harness {
        Harness::Claude => {
            let session = match resume {
                None if review => CliSession::Ephemeral,
                Some(id) => CliSession::Resume(id),
                // matos's id names the session's first Claude session; once
                // taken, by Claude or before a switch of CLI, a new one is
                // needed.
                None if recorded.is_some() => CliSession::New(Uuid::now_v7()),
                None => CliSession::New(start.session_id),
            };
            let mut command = process::command(&context.claude, &repository);
            command
                .args(claude::arguments(&ClaudeTurn {
                    session: &session,
                    model: start.model.as_deref(),
                    instructions: &instructions,
                    read_only: review,
                }))
                .env("DISABLE_AUTOUPDATER", "1");
            (command, Box::new(ClaudeDriver::new(&start.prompt)))
        }
        Harness::Codex => {
            let cwd = repository.to_string_lossy().into_owned();
            let mut command = process::command(&context.codex, &repository);
            command.args(codex::arguments(&cwd, review));
            let driver = CodexDriver::new(CodexTurn {
                cwd,
                model: start.model.clone(),
                instructions: format!(
                    "{instructions}\n\nThe network is closed in this sandbox: do not try to fetch or push."
                ),
                prompt: start.prompt.clone(),
                resume,
                read_only: review,
            });
            (command, Box::new(driver))
        }
    };
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let ran = drive(
        command,
        driver,
        start,
        &mut publisher,
        cancel,
        session_file.as_deref(),
    )
    .await;
    if review && let Some(reason) = left_behind(&repository, start, before.as_deref()).await {
        return Finish {
            head: before,
            ..Finish::failed(reason)
        };
    }
    let after = workspace::head(&repository).await.ok().flatten();
    let commits = workspace::commits_since(&repository, before.as_deref())
        .await
        .unwrap_or_default();
    let (outcome, summary) = match ran {
        Ran::NotStarted(reason) => (Outcome::Failed, Some(reason)),
        Ran::Stopped(Outcome::Cancelled) => (Outcome::Cancelled, None),
        Ran::Stopped(_) => (
            Outcome::Failed,
            Some(format!(
                "the turn ran longer than {} s and was stopped",
                start.limits.deadline_secs
            )),
        ),
        Ran::Result(true, summary) => (Outcome::Completed, summary),
        Ran::Result(false, summary) => (Outcome::Failed, summary),
        Ran::NoResult { name, stderr } => (
            Outcome::Failed,
            Some(if stderr.is_empty() {
                format!("{name} stopped without a result")
            } else {
                format!("{name} stopped without a result: {stderr}")
            }),
        ),
    };
    // Whatever the outcome, commits made are worth keeping on the forge.
    let push = if start.push && !review && !commits.is_empty() {
        Some(
            publish::push_session(
                &repository,
                &start.workspace.repository,
                &start.workspace.base_branch,
                &start.workspace.branch,
            )
            .await,
        )
    } else {
        None
    };
    Finish {
        outcome,
        summary,
        head: after,
        commits,
        push,
    }
}

/// Why a reviewer's turn fails when it changed the working copy, once the
/// copy is put back as the author left it; `None` when it changed nothing.
async fn left_behind(
    repository: &std::path::Path,
    start: &TurnStart,
    before: Option<&str>,
) -> Option<String> {
    let head = workspace::head(repository).await.ok().flatten();
    let branch = workspace::current_branch(repository).await.ok().flatten();
    let dirty = workspace::is_dirty(repository).await.unwrap_or(true);
    if head.as_deref() == before
        && branch.as_deref() == Some(start.workspace.branch.as_str())
        && !dirty
    {
        return None;
    }
    let restored = match before {
        Some(before) => workspace::restore(repository, &start.workspace.branch, before)
            .await
            .map_err(|error| error.to_string()),
        None => Err("the branch had no commit".to_owned()),
    };
    tracing::warn!(run_id = %start.run_id, restored = restored.is_ok(), "a reviewer changed the working copy");
    Some(match restored {
        Ok(()) => "le relecteur a modifié la copie de travail : ses changements ont été annulés et la relecture n'est pas retenue".to_owned(),
        Err(error) => format!("le relecteur a modifié la copie de travail, qui n'a pas pu être remise en état ({error}) : vérifiez-la avant le prochain tour"),
    })
}

/// How the CLI's run ended.
enum Ran {
    NotStarted(String),
    /// Cancelled, or past its deadline (`Failed`).
    Stopped(Outcome),
    Result(bool, Option<String>),
    NoResult {
        name: &'static str,
        stderr: String,
    },
}

/// Runs the CLI and its driver until the turn ends: writes what the
/// driver asks, publishes what it understood, gathers the deltas, and
/// stops the CLI on cancel or past the deadline.
async fn drive<E: Events>(
    mut command: tokio::process::Command,
    mut driver: Box<dyn Driver>,
    start: &TurnStart,
    publisher: &mut Publisher<E>,
    mut cancel: watch::Receiver<bool>,
    session_file: Option<&std::path::Path>,
) -> Ran {
    let name = driver.name();
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => return Ran::NotStarted(format!("starting {name}: {error}")),
    };
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        process::stop(&mut child).await;
        return Ran::NotStarted(format!("{name}'s pipes are missing"));
    };
    let stderr_tail = tokio::spawn(tail(stderr));
    let mut stdin = Some(stdin);
    if let Err(error) = write_lines(&mut stdin, &driver.opening()).await {
        process::stop(&mut child).await;
        return Ran::NotStarted(format!("sending the prompt to {name}: {error}"));
    }

    let mut lines = BufReader::new(stdout).lines();
    let mut deltas = String::new();
    let mut flush = tokio::time::interval(DELTA_EVERY);
    let deadline = tokio::time::sleep(Duration::from_secs(u64::from(start.limits.deadline_secs)));
    tokio::pin!(deadline);
    // Armed once the CLI was asked to stop its turn.
    // The process groups to kill once a stopped turn's CLI is gone.
    let mut leftovers: Vec<u32> = Vec::new();
    let grace = tokio::time::sleep(INTERRUPT_GRACE);
    tokio::pin!(grace);
    let mut result: Option<(bool, Option<String>)> = None;
    let mut stopped: Option<Outcome> = None;

    loop {
        let stop = tokio::select! {
            line = lines.next_line() => {
                let line = match line {
                    Ok(Some(line)) => line,
                    Ok(None) => break,
                    Err(error) => {
                        tracing::warn!(%error, "reading {name}'s output");
                        break;
                    }
                };
                if line.len() > LINE_MAX_BYTES {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let reaction = driver.line(&value);
                if let Err(error) = write_lines(&mut stdin, &reaction.send).await {
                    tracing::warn!(%error, "writing to {name}");
                }
                for parsed in reaction.parsed {
                    match parsed {
                        // A reviewer's CLI session is not the session's.
                        Parsed::Started { .. } if start.role == TurnRole::Reviewer => {}
                        Parsed::Started { cli_session_id } => {
                            if let Some(file) = session_file
                                && let Err(error) = tokio::fs::write(
                                    file,
                                    Recorded::format(start.harness, &cli_session_id),
                                )
                                .await
                            {
                                tracing::warn!(%error, "the CLI session could not be recorded");
                            }
                            publisher.publish(RunnerEvent::SessionStarted(SessionStarted {
                                run_id: start.run_id,
                                session_id: start.session_id,
                                harness: start.harness,
                                cli_session_id,
                            })).await;
                        }
                        Parsed::Event(TurnEventKind::Delta { text }) => deltas.push_str(&text),
                        Parsed::Event(event) => {
                            send_deltas(publisher, &mut deltas).await;
                            publisher.event(event).await;
                        }
                        Parsed::Finished { ok, summary, limit } => {
                            if let Some(kind) = limit {
                                limited(publisher, start, kind, None).await;
                            }
                            result = Some((ok, summary));
                            // The CLI ends once its stdin is closed.
                            stdin.take();
                        }
                        Parsed::Limited { kind, resets_at } => {
                            limited(publisher, start, kind, resets_at).await;
                        }
                    }
                }
                None
            }
            _ = flush.tick() => {
                send_deltas(publisher, &mut deltas).await;
                None
            }
            changed = cancel.changed(), if stopped.is_none() => {
                (changed.is_err() || *cancel.borrow()).then_some(Outcome::Cancelled)
            }
            () = &mut deadline, if stopped.is_none() => Some(Outcome::Failed),
            () = &mut grace, if stopped.is_some() => break,
        };
        if let Some(outcome) = stop {
            stopped = Some(outcome);
            // Read before the CLI is asked anything: Codex tears its outer
            // sandbox down as soon as it is interrupted, which orphans the
            // command running inside before a later look could find it.
            leftovers = process::groups_under(&child);
            // A CLI that can be asked ends its turn itself, its commands
            // with it; otherwise it is stopped at once.
            let interrupt = driver.interrupt();
            if interrupt.is_empty() || write_lines(&mut stdin, &interrupt).await.is_err() {
                break;
            }
            grace
                .as_mut()
                .reset(tokio::time::Instant::now() + INTERRUPT_GRACE);
        }
    }
    send_deltas(publisher, &mut deltas).await;
    // A stopped turn must leave nothing running. A CLI asked to interrupt
    // (Codex) may end its turn and exit cleanly while a sandboxed command it
    // started, in a session of its own, keeps going: its groups are read now,
    // while the CLI still holds them, and killed once it is gone.
    if stopped.is_some() {
        for group in process::groups_under(&child) {
            if !leftovers.contains(&group) {
                leftovers.push(group);
            }
        }
    }
    drop(stdin);
    // A CLI stopped without a result ends at once; otherwise it has a
    // moment to exit on its own.
    let exited = (stopped.is_none() || result.is_some())
        && tokio::time::timeout(Duration::from_secs(10), child.wait())
            .await
            .is_ok();
    if !exited {
        process::stop(&mut child).await;
    }
    process::kill_groups(&leftovers).await;
    let stderr = stderr_tail.await.unwrap_or_default();
    match (stopped, result) {
        (Some(outcome), _) => Ran::Stopped(outcome),
        (None, Some((ok, summary))) => Ran::Result(ok, summary),
        (None, None) => Ran::NoResult { name, stderr },
    }
}

async fn write_lines(stdin: &mut Option<ChildStdin>, lines: &[String]) -> std::io::Result<()> {
    if lines.is_empty() {
        return Ok(());
    }
    let Some(stdin) = stdin else {
        return Err(std::io::Error::new(
            std::io::ErrorKind::BrokenPipe,
            "stdin is closed",
        ));
    };
    for line in lines {
        stdin.write_all(format!("{line}\n").as_bytes()).await?;
    }
    stdin.flush().await
}

async fn send_deltas<E: Events>(publisher: &mut Publisher<E>, deltas: &mut String) {
    if !deltas.is_empty() {
        let text = std::mem::take(deltas);
        publisher.event(TurnEventKind::Delta { text }).await;
    }
}

async fn limited<E: Events>(
    publisher: &Publisher<E>,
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

#[cfg(test)]
mod tests {
    use std::{
        path::Path,
        sync::{Mutex, PoisonError},
    };

    use matos_runner_protocol::{Limits, TurnRole, Workspace};

    use super::*;

    #[test]
    fn a_recorded_session_names_its_cli() {
        let codex = Recorded::parse(&Recorded::format(Harness::Codex, "thr-1"));
        assert_eq!(
            codex,
            Some(Recorded {
                harness: Harness::Codex,
                id: "thr-1".into()
            })
        );
        assert_eq!(
            Recorded::parse("0b0e8c1e-claude-session\n"),
            Some(Recorded {
                harness: Harness::Claude,
                id: "0b0e8c1e-claude-session".into()
            }),
            "a record from before Codex is Claude's"
        );
        assert_eq!(Recorded::parse(""), None);
        assert_eq!(Recorded::parse("vibe:x"), None);
    }

    fn start(harness: Harness, cli_session_id: Option<&str>) -> TurnStart {
        TurnStart {
            run_id: Uuid::now_v7(),
            session_id: Uuid::now_v7(),
            runner_id: RunnerId::try_from("poste-local".to_owned()).unwrap(),
            harness,
            model: None,
            workspace: Workspace {
                repository: String::new(),
                base_branch: "main".into(),
                branch: "matos/12-hello".into(),
            },
            cli_session_id: cli_session_id.map(str::to_owned),
            prompt: "Dis bonjour".into(),
            instructions: Some("Be brief.".into()),
            limits: Limits { deadline_secs: 60 },
            push: false,
            role: TurnRole::Author,
        }
    }

    #[test]
    fn a_cli_never_resumes_the_other_clis_session() {
        let claude = Recorded {
            harness: Harness::Claude,
            id: "claude-1".into(),
        };
        assert_eq!(
            resumed(&start(Harness::Claude, None), Some(&claude)),
            Some("claude-1".into())
        );
        assert_eq!(resumed(&start(Harness::Codex, None), Some(&claude)), None);
        assert_eq!(
            resumed(&start(Harness::Codex, Some("claude-1")), Some(&claude)),
            None,
            "matos sent back Claude's session to Codex"
        );
        assert_eq!(
            resumed(&start(Harness::Codex, Some("thr-9")), Some(&claude)),
            Some("thr-9".into())
        );
        assert_eq!(resumed(&start(Harness::Codex, Some("")), None), None);
    }

    #[derive(Default)]
    struct Recorder(Mutex<Vec<RunnerEvent>>);

    impl Recorder {
        fn events(&self) -> Vec<RunnerEvent> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        }
    }

    impl Events for Recorder {
        async fn publish(&self, event: RunnerEvent, _: &RunnerId) -> Result<(), BusError> {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(event);
            Ok(())
        }
    }

    fn git(cwd: &Path, args: &[&str]) {
        let status = std::process::Command::new("git")
            .current_dir(cwd)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }

    /// A runner whose `codex` is `script`, and a bare origin with one
    /// commit on `main`, in a fresh temporary folder.
    async fn runner(script: &str) -> (Arc<Context<Recorder>>, PathBuf, String) {
        let root = std::env::temp_dir().join(format!("matos-runner-{}", Uuid::now_v7()));
        let seed = root.join("seed");
        tokio::fs::create_dir_all(&seed).await.unwrap();
        git(&seed, &["init", "--quiet", "--initial-branch", "main"]);
        git(
            &seed,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "--quiet",
                "--allow-empty",
                "-m",
                "first",
            ],
        );
        let origin = root.join("origin.git");
        git(
            &root,
            &[
                "clone",
                "--quiet",
                "--bare",
                &seed.to_string_lossy(),
                &origin.to_string_lossy(),
            ],
        );
        let bin = root.join("bin");
        tokio::fs::create_dir_all(&bin).await.unwrap();
        let codex = bin.join("codex");
        tokio::fs::write(&codex, script).await.unwrap();
        let mut permissions = tokio::fs::metadata(&codex).await.unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        tokio::fs::set_permissions(&codex, permissions)
            .await
            .unwrap();
        let context = Arc::new(Context {
            runner: RunnerId::try_from("poste-local".to_owned()).unwrap(),
            bus: Recorder::default(),
            sessions: Sessions::new(root.join("runner")),
            claude: PathBuf::from("/nonexistent/claude"),
            codex,
            gh: PathBuf::from("/nonexistent/gh"),
        });
        (context, bin, origin.to_string_lossy().into_owned())
    }

    fn codex_start(origin: &str, session_id: Uuid) -> TurnStart {
        let mut start = start(Harness::Codex, None);
        start.session_id = session_id;
        start.workspace.repository = origin.to_owned();
        start
    }

    /// The handshake of codex-cli 0.174.0, each line the runner sends kept
    /// in `stdin` next to the script.
    const HANDSHAKE: &str = r#"#!/bin/sh
dir=$(dirname "$0")
printf '%s\n' "$@" > "$dir/args"
keep() { read -r line; printf '%s\n' "$line" >> "$dir/stdin"; }
keep
echo '{"id":"initialize","result":{"userAgent":"fake/0.174.0"}}'
keep
keep
echo '{"id":"thread","result":{"thread":{"id":"thr-1","turns":[]},"approvalPolicy":"never","approvalsReviewer":"user","sandbox":{"type":"workspaceWrite","writableRoots":[],"networkAccess":false}}}'
echo '{"method":"thread/started","params":{"thread":{"id":"thr-1"}}}'
keep
echo '{"id":"turn","result":{"turn":{"id":"turn-1","items":[],"status":"inProgress"}}}'
"#;

    const ONE_TURN: &str = r#"echo '{"method":"turn/started","params":{"threadId":"thr-1","turn":{"id":"turn-1","items":[],"status":"inProgress"}}}'
echo '{"id":0,"method":"item/commandExecution/requestApproval","params":{"threadId":"thr-1","turnId":"turn-1","itemId":"c1","startedAtMs":0,"command":"git push"}}'
keep
echo '{"method":"item/agentMessage/delta","params":{"threadId":"thr-1","turnId":"turn-1","itemId":"m1","delta":"Je "}}'
echo '{"method":"item/agentMessage/delta","params":{"threadId":"thr-1","turnId":"turn-1","itemId":"m1","delta":"commite."}}'
echo '{"method":"item/started","params":{"threadId":"thr-1","turnId":"turn-1","startedAtMs":1,"item":{"type":"commandExecution","id":"c2","command":"git commit","status":"inProgress","exitCode":null,"aggregatedOutput":null}}}'
echo bonjour > hello.txt
git add hello.txt
git -c user.name=t -c user.email=t@t commit --quiet -m "feat: say hello"
echo '{"method":"item/completed","params":{"threadId":"thr-1","turnId":"turn-1","completedAtMs":2,"item":{"type":"commandExecution","id":"c2","command":"git commit","status":"completed","exitCode":0,"aggregatedOutput":"1 file changed"}}}'
echo '{"method":"item/completed","params":{"threadId":"thr-1","turnId":"turn-1","completedAtMs":3,"item":{"type":"agentMessage","id":"m1","text":"Je commite."}}}'
echo '{"method":"thread/tokenUsage/updated","params":{"threadId":"thr-1","turnId":"turn-1","tokenUsage":{"total":{"inputTokens":900,"outputTokens":80,"cachedInputTokens":0,"reasoningOutputTokens":0,"totalTokens":980},"last":{"inputTokens":900,"outputTokens":80,"cachedInputTokens":0,"reasoningOutputTokens":0,"totalTokens":980}}}}'
echo '{"method":"turn/completed","params":{"threadId":"thr-1","turn":{"id":"turn-1","items":[],"status":"completed","error":null}}}'
cat > /dev/null
"#;

    async fn last_finish(context: &Context<Recorder>) -> TurnFinished {
        match context.bus.events().pop() {
            Some(RunnerEvent::TurnFinished(finished)) => finished,
            other => panic!("the turn's end expected last, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_codex_turn_runs_reports_its_commits_and_the_next_resumes_its_thread() {
        let (context, bin, origin) = runner(&format!("{HANDSHAKE}{ONE_TURN}")).await;
        let session_id = Uuid::now_v7();
        let (_cancel, cancelled) = watch::channel(false);

        let mut first = codex_start(&origin, session_id);
        first.push = true;
        run(Arc::clone(&context), first, cancelled.clone()).await;

        let finished = last_finish(&context).await;
        assert_eq!(finished.outcome, Outcome::Completed);
        assert_eq!(finished.summary.as_deref(), Some("Je commite."));
        assert_eq!(finished.commits.len(), 1);
        assert_eq!(finished.commits[0].subject, "feat: say hello");
        assert_eq!(
            finished.push,
            Some(PushReport {
                branch: "matos/12-hello".into(),
                pushed: true,
                reason: None,
            }),
            "the turn's commit is pushed"
        );
        let pushed = std::process::Command::new("git")
            .args([
                "--git-dir",
                &origin,
                "rev-parse",
                "refs/heads/matos/12-hello",
            ])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&pushed.stdout).trim(),
            finished.head.as_deref().unwrap()
        );
        let events = context.bus.events();
        assert!(events.iter().any(|event| matches!(
            event,
            RunnerEvent::SessionStarted(started)
                if started.harness == Harness::Codex && started.cli_session_id == "thr-1"
        )));
        let kinds: Vec<TurnEventKind> = events
            .iter()
            .filter_map(|event| match event {
                RunnerEvent::TurnEvent(event) => Some(event.event.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            kinds,
            [
                TurnEventKind::Delta {
                    text: "Je commite.".into()
                },
                TurnEventKind::ToolUse {
                    id: "c2".into(),
                    name: "shell".into(),
                    input: serde_json::json!({"command": "git commit"}),
                },
                TurnEventKind::ToolResult {
                    id: "c2".into(),
                    ok: true,
                    output: "1 file changed".into(),
                },
                TurnEventKind::Text {
                    text: "Je commite.".into()
                },
                TurnEventKind::Usage {
                    input_tokens: 900,
                    output_tokens: 80,
                    cost_usd: None,
                },
            ]
        );
        let arguments = tokio::fs::read_to_string(bin.join("args")).await.unwrap();
        assert!(arguments.contains("approval_policy=\"never\""));
        let sent = tokio::fs::read_to_string(bin.join("stdin")).await.unwrap();
        let sent: Vec<Value> = sent
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(sent[2]["method"], "thread/start");
        let instructions = sent[2]["params"]["developerInstructions"].as_str().unwrap();
        assert!(instructions.starts_with(RUNNER_INSTRUCTIONS));
        assert!(instructions.contains("Be brief."));
        assert_eq!(
            sent[4],
            serde_json::json!({"id": 0, "result": {"decision": "decline"}}),
            "the approval was refused at once"
        );

        tokio::fs::remove_file(bin.join("stdin")).await.unwrap();
        let mut next = codex_start(&origin, session_id);
        next.prompt = "Et au revoir".into();
        run(Arc::clone(&context), next, cancelled).await;

        let second = last_finish(&context).await;
        assert_eq!(second.outcome, Outcome::Completed);
        assert_eq!(second.push, None, "a turn without commits pushes nothing");
        let sent = tokio::fs::read_to_string(bin.join("stdin")).await.unwrap();
        let thread: Value = serde_json::from_str(sent.lines().nth(2).unwrap()).unwrap();
        assert_eq!(thread["method"], "thread/resume");
        assert_eq!(thread["params"]["threadId"], "thr-1");
    }

    /// The handshake of a reviewer's thread: Codex applies its read-only
    /// sandbox.
    fn review_handshake() -> String {
        let writable =
            r#""sandbox":{"type":"workspaceWrite","writableRoots":[],"networkAccess":false}"#;
        assert!(HANDSHAKE.contains(writable));
        HANDSHAKE.replace(
            writable,
            r#""sandbox":{"type":"readOnly","networkAccess":false}"#,
        )
    }

    /// A reviewer that reads, then gives its verdict; `act` runs in the
    /// working copy before it answers.
    fn review_script(act: &str) -> String {
        format!(
            "{}{act}\n{}",
            review_handshake(),
            r#"printf '%s\n' '{"method":"item/completed","params":{"threadId":"thr-1","turnId":"turn-1","completedAtMs":3,"item":{"type":"agentMessage","id":"m1","text":"Relu.\n```json\n{\"verdict\":\"approved\",\"objections\":[]}\n```"}}}'
echo '{"method":"turn/completed","params":{"threadId":"thr-1","turn":{"id":"turn-1","items":[],"status":"completed","error":null}}}'
cat > /dev/null
"#
        )
    }

    fn reviewer_start(origin: &str, session_id: Uuid) -> TurnStart {
        let mut start = codex_start(origin, session_id);
        start.role = TurnRole::Reviewer;
        start.prompt = "Relis le travail".into();
        // Asked by mistake: a reviewer never pushes.
        start.push = true;
        start
    }

    /// A session whose author committed once, with Codex.
    async fn authored() -> (Arc<Context<Recorder>>, PathBuf, String, Uuid) {
        let (context, bin, origin) = runner(&format!("{HANDSHAKE}{ONE_TURN}")).await;
        let session_id = Uuid::now_v7();
        let (_cancel, cancelled) = watch::channel(false);
        run(
            Arc::clone(&context),
            codex_start(&origin, session_id),
            cancelled,
        )
        .await;
        assert_eq!(last_finish(&context).await.outcome, Outcome::Completed);
        tokio::fs::remove_file(bin.join("stdin")).await.unwrap();
        tokio::fs::remove_file(bin.join("args")).await.unwrap();
        (context, bin, origin, session_id)
    }

    async fn review(context: &Arc<Context<Recorder>>, bin: &Path, script: &str, start: TurnStart) {
        tokio::fs::write(bin.join("codex"), script).await.unwrap();
        let before = context.bus.events().len();
        let (_cancel, cancelled) = watch::channel(false);
        run(Arc::clone(context), start, cancelled).await;
        assert!(
            !context.bus.events()[before..]
                .iter()
                .any(|event| matches!(event, RunnerEvent::SessionStarted(_))),
            "a reviewer's CLI session is never reported as the session's"
        );
    }

    #[tokio::test]
    async fn a_codex_reviewer_reads_only_in_a_fresh_thread_and_records_nothing() {
        let (context, bin, origin, session_id) = authored().await;
        let repository = context.sessions.repository(session_id);
        let head = workspace::head(&repository).await.unwrap();

        review(
            &context,
            &bin,
            &review_script(""),
            reviewer_start(&origin, session_id),
        )
        .await;

        let finished = last_finish(&context).await;
        assert_eq!(finished.outcome, Outcome::Completed);
        assert!(
            finished
                .summary
                .unwrap()
                .contains(r#""verdict":"approved""#)
        );
        assert!(finished.commits.is_empty());
        assert_eq!(finished.push, None, "a reviewer never pushes");
        assert_eq!(finished.head, head);
        let arguments = tokio::fs::read_to_string(bin.join("args")).await.unwrap();
        assert!(arguments.contains("sandbox_mode=\"read-only\""));
        assert!(!arguments.contains("workspace-write"));
        let sent: Vec<Value> = tokio::fs::read_to_string(bin.join("stdin"))
            .await
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(
            sent[2]["method"], "thread/start",
            "the author's thread is not resumed"
        );
        assert_eq!(sent[2]["params"]["sandbox"], "read-only");
        assert_eq!(sent[2]["params"]["ephemeral"], true);
        let instructions = sent[2]["params"]["developerInstructions"].as_str().unwrap();
        assert!(instructions.starts_with("You are the reviewer"));
        assert!(!instructions.contains("{base}"));
        assert_eq!(
            tokio::fs::read_to_string(repository.parent().unwrap().join(CLI_SESSION_FILE))
                .await
                .unwrap(),
            "codex:thr-1",
            "the author's CLI session stays the one to resume"
        );
    }

    #[tokio::test]
    async fn a_reviewer_is_refused_a_working_copy_with_uncommitted_changes() {
        let (context, bin, origin, session_id) = authored().await;
        let repository = context.sessions.repository(session_id);
        tokio::fs::write(repository.join("brouillon.txt"), "pas commité")
            .await
            .unwrap();

        review(
            &context,
            &bin,
            &review_script(""),
            reviewer_start(&origin, session_id),
        )
        .await;

        let finished = last_finish(&context).await;
        assert_eq!(finished.outcome, Outcome::Failed);
        assert_eq!(finished.summary.as_deref(), Some(DIRTY_REFUSAL));
        assert!(
            !bin.join("args").exists(),
            "the CLI is not started on a dirty copy"
        );
        assert!(
            repository.join("brouillon.txt").exists(),
            "nothing is thrown away"
        );
    }

    #[tokio::test]
    async fn a_reviewer_that_changes_the_copy_fails_and_its_changes_are_undone() {
        let (context, bin, origin, session_id) = authored().await;
        let repository = context.sessions.repository(session_id);
        let head = workspace::head(&repository).await.unwrap();

        review(
            &context,
            &bin,
            &review_script(
                r#"echo corrigé > hello.txt
echo neuf > neuf.txt
git add -A
git -c user.name=t -c user.email=t@t commit --quiet -m "fix: by the reviewer""#,
            ),
            reviewer_start(&origin, session_id),
        )
        .await;

        let finished = last_finish(&context).await;
        assert_eq!(finished.outcome, Outcome::Failed);
        assert!(finished.summary.unwrap().contains("annulés"));
        assert!(finished.commits.is_empty());
        assert_eq!(workspace::head(&repository).await.unwrap(), head);
        assert!(!workspace::is_dirty(&repository).await.unwrap());
        assert!(!repository.join("neuf.txt").exists());
        assert_eq!(
            tokio::fs::read_to_string(repository.join("hello.txt"))
                .await
                .unwrap(),
            "bonjour\n"
        );
    }

    #[tokio::test]
    async fn a_claude_reviewer_has_only_reading_tools_and_a_session_nobody_resumes() {
        let (context, bin, origin, session_id) = authored().await;
        let claude = bin.join("claude");
        tokio::fs::write(
            &claude,
            r#"#!/bin/sh
dir=$(dirname "$0")
printf '%s\n' "$@" > "$dir/claude-args"
read -r line
echo '{"type":"system","subtype":"init","session_id":"relecteur-1"}'
echo '{"type":"result","subtype":"success","is_error":false,"result":"Relu.","usage":{}}'
"#,
        )
        .await
        .unwrap();
        let mut permissions = tokio::fs::metadata(&claude).await.unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        tokio::fs::set_permissions(&claude, permissions)
            .await
            .unwrap();
        let context = Arc::new(Context {
            runner: context.runner.clone(),
            bus: Recorder::default(),
            sessions: context.sessions.clone(),
            claude,
            codex: context.codex.clone(),
            gh: context.gh.clone(),
        });
        let mut start = reviewer_start(&origin, session_id);
        start.harness = Harness::Claude;
        // The author's session, sent back by matos: a reviewer ignores it.
        start.cli_session_id = Some("thr-1".into());
        let (_cancel, cancelled) = watch::channel(false);

        run(Arc::clone(&context), start, cancelled).await;

        let finished = last_finish(&context).await;
        assert_eq!(finished.outcome, Outcome::Completed);
        assert_eq!(finished.summary.as_deref(), Some("Relu."));
        assert!(
            !context
                .bus
                .events()
                .iter()
                .any(|event| matches!(event, RunnerEvent::SessionStarted(_)))
        );
        let arguments: Vec<String> = tokio::fs::read_to_string(bin.join("claude-args"))
            .await
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect();
        let pair = |a: &str, b: &str| arguments.windows(2).any(|w| w == [a, b]);
        assert!(pair("--permission-mode", "dontAsk"));
        assert!(pair("--tools", claude::REVIEW_TOOLS));
        assert!(arguments.contains(&"--no-session-persistence".to_owned()));
        assert!(!arguments.contains(&"--resume".to_owned()));
        assert!(!arguments.contains(&"--session-id".to_owned()));
        assert_eq!(
            tokio::fs::read_to_string(
                context
                    .sessions
                    .repository(session_id)
                    .parent()
                    .unwrap()
                    .join(CLI_SESSION_FILE)
            )
            .await
            .unwrap(),
            "codex:thr-1"
        );
    }

    async fn started(context: &Context<Recorder>) {
        for _ in 0..200 {
            if context
                .bus
                .events()
                .iter()
                .any(|event| matches!(event, RunnerEvent::TurnEvent(_)))
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("the turn did not start: {:?}", context.bus.events());
    }

    #[tokio::test]
    async fn a_cancelled_codex_turn_is_interrupted_and_ends_cancelled() {
        let script = format!(
            "{HANDSHAKE}{}",
            r#"echo '{"method":"item/completed","params":{"threadId":"thr-1","turnId":"turn-1","completedAtMs":1,"item":{"type":"agentMessage","id":"m1","text":"Je travaille."}}}'
while read -r line; do
  printf '%s\n' "$line" >> "$dir/stdin"
  case "$line" in
    *turn/interrupt*)
      echo '{"id":"interrupt","result":{}}'
      echo '{"method":"turn/completed","params":{"threadId":"thr-1","turn":{"id":"turn-1","items":[],"status":"interrupted","error":null}}}' ;;
  esac
done
"#
        );
        let (context, bin, origin) = runner(&script).await;
        let (cancel, cancelled) = watch::channel(false);
        let turn = tokio::spawn(run(
            Arc::clone(&context),
            codex_start(&origin, Uuid::now_v7()),
            cancelled,
        ));
        started(&context).await;

        cancel.send(true).unwrap();
        tokio::time::timeout(Duration::from_secs(4), turn)
            .await
            .expect("an interrupted turn ends before the grace is over")
            .unwrap();

        let finished = last_finish(&context).await;
        assert_eq!(finished.outcome, Outcome::Cancelled);
        let sent = tokio::fs::read_to_string(bin.join("stdin")).await.unwrap();
        assert!(sent.contains(r#""method":"turn/interrupt""#));
    }

    #[tokio::test]
    async fn a_codex_that_ignores_the_interrupt_is_stopped_with_its_commands() {
        let script = format!(
            "{HANDSHAKE}{}",
            r#"sleep 300 &
echo $! > "$dir/sleeper"
echo '{"method":"item/agentMessage/delta","params":{"threadId":"thr-1","turnId":"turn-1","itemId":"m1","delta":"Je "}}'
cat > /dev/null
"#
        );
        let (context, bin, origin) = runner(&script).await;
        let (cancel, cancelled) = watch::channel(false);
        let turn = tokio::spawn(run(
            Arc::clone(&context),
            codex_start(&origin, Uuid::now_v7()),
            cancelled,
        ));
        started(&context).await;

        cancel.send(true).unwrap();
        tokio::time::timeout(INTERRUPT_GRACE + Duration::from_secs(10), turn)
            .await
            .expect("the turn ends once the grace is over")
            .unwrap();

        assert_eq!(last_finish(&context).await.outcome, Outcome::Cancelled);
        let sleeper = tokio::fs::read_to_string(bin.join("sleeper"))
            .await
            .unwrap();
        let alive = tokio::process::Command::new("kill")
            .args(["-0", sleeper.trim()])
            .stderr(Stdio::null())
            .status()
            .await
            .unwrap();
        assert!(!alive.success(), "the CLI's commands are stopped with it");
    }
}
