use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use anyhow::Context as _;
use clap::Parser;
use matos_args::{LogArgs, ObservabilityArgs};
use matos_runner::{
    bus::{Bus, BusArgs},
    harness,
    turn::{self, Context},
    workspace::Sessions,
};
use matos_runner_protocol::{Job, RunnerAnnounced, RunnerEvent, RunnerId};
use tokio::{
    sync::{Semaphore, watch},
    task::JoinSet,
};
use uuid::Uuid;

const POLL_EVERY: Duration = Duration::from_millis(500);

#[derive(Debug, Parser)]
#[command(name = "matos-runner", version)]
struct Args {
    /// This runner's stable name, like a host name: sessions come back to it.
    #[arg(long = "runner-id", env = "RUNNER_ID")]
    id: String,
    /// A human name shown in matos. Unset, the runner id.
    #[arg(long = "runner-name", env = "RUNNER_NAME")]
    name: Option<String>,
    /// Where the sessions' working copies live. Unset, `~/.matos-runner`.
    #[arg(long = "runner-root", env = "RUNNER_ROOT")]
    root: Option<PathBuf>,
    #[arg(long = "runner-labels", env = "RUNNER_LABELS", value_delimiter = ',')]
    labels: Vec<String>,
    /// Turns run at the same time; the next ones wait.
    #[arg(
        long = "runner-max-parallel",
        env = "RUNNER_MAX_PARALLEL",
        default_value_t = 2
    )]
    max_parallel: usize,
    #[arg(
        long = "runner-heartbeat-secs",
        env = "RUNNER_HEARTBEAT_SECS",
        default_value_t = 30
    )]
    heartbeat_secs: u32,
    #[arg(long = "claude-bin", env = "CLAUDE_BIN", default_value = "claude")]
    claude: PathBuf,
    #[arg(long = "codex-bin", env = "CODEX_BIN", default_value = "codex")]
    codex: PathBuf,
    /// GitHub's CLI, signed in on this machine: it opens the pull requests
    /// of the sessions integrated in that mode.
    #[arg(long = "gh-bin", env = "GH_BIN", default_value = "gh")]
    gh: PathBuf,
    #[command(flatten)]
    bus: BusArgs,
    #[command(flatten)]
    log: LogArgs,
    #[command(flatten)]
    observability: ObservabilityArgs,
}

/// The turns this runner is running, to cancel them.
type Running = Arc<Mutex<HashMap<Uuid, watch::Sender<bool>>>>;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let _telemetry = matos_telemetry::init("matos-runner", &args.log, &args.observability)?;

    let runner = RunnerId::try_from(args.id.clone()).context("RUNNER_ID")?;
    let root = match args.root.clone() {
        Some(root) => root,
        None => std::env::var_os("HOME")
            .map(|home| PathBuf::from(home).join(".matos-runner"))
            .context("RUNNER_ROOT is unset and so is HOME")?,
    };
    let bus = Bus::connect(&args.bus, &runner)
        .await
        .context("connecting to iggy")?;
    let context = Arc::new(Context {
        runner: runner.clone(),
        bus: bus.clone(),
        sessions: Sessions::new(&root),
        claude: args.claude.clone(),
        codex: args.codex.clone(),
        gh: args.gh.clone(),
    });
    tracing::warn!(
        "turns run with the rights of this account, with no sandbox for Claude Code and Codex's own sandbox: run the runner under an account of its own"
    );
    tracing::info!(%runner, root = %root.display(), "runner started");

    let (stop, stopped) = watch::channel(false);
    tokio::spawn(async move {
        matos_telemetry::shutdown_signal().await;
        let _ = stop.send(true);
    });

    let announcing = tokio::spawn(announce(
        bus.clone(),
        RunnerAnnouncement {
            runner: runner.clone(),
            name: args.name.clone().unwrap_or_else(|| runner.to_string()),
            labels: args.labels.clone(),
            heartbeat_secs: args.heartbeat_secs.max(1),
            claude: args.claude.clone(),
            codex: args.codex.clone(),
        },
        stopped.clone(),
    ));

    let running: Running = Arc::default();
    let mut turns = JoinSet::new();
    take_jobs(
        &context,
        &running,
        &mut turns,
        Arc::new(Semaphore::new(args.max_parallel.max(1))),
        stopped,
    )
    .await;

    tracing::info!(
        running = turns.len(),
        "runner stopping: cancelling its turns"
    );
    for cancel in running
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .values()
    {
        let _ = cancel.send(true);
    }
    while turns.join_next().await.is_some() {}
    announcing.abort();
    Ok(())
}

async fn take_jobs(
    context: &Arc<Context>,
    running: &Running,
    turns: &mut JoinSet<()>,
    slots: Arc<Semaphore>,
    mut stopped: watch::Receiver<bool>,
) {
    // A job read twice (redelivery) starts its turn once.
    let mut seen: HashSet<Uuid> = HashSet::new();
    loop {
        tokio::select! {
            _ = stopped.wait_for(|stop| *stop) => return,
            () = tokio::time::sleep(POLL_EVERY) => {}
        }
        let jobs = match context.bus.poll_jobs(10).await {
            Ok(jobs) => jobs,
            Err(error) => {
                tracing::warn!(%error, "polling jobs failed");
                continue;
            }
        };
        for job in jobs {
            if job.body.runner_id() != &context.runner {
                continue;
            }
            match job.body {
                Job::TurnStart(start) => {
                    if !seen.insert(start.run_id) {
                        continue;
                    }
                    let run_id = start.run_id;
                    tracing::info!(%run_id, session_id = %start.session_id, "turn received");
                    let (cancel, cancelled) = watch::channel(false);
                    running
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(run_id, cancel);
                    let (context, running, slots) =
                        (Arc::clone(context), Arc::clone(running), Arc::clone(&slots));
                    turns.spawn(async move {
                        if let Ok(_slot) = slots.acquire_owned().await {
                            turn::run(context, start, cancelled).await;
                        }
                        running
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .remove(&run_id);
                    });
                }
                Job::SessionIntegrate(integrate) => {
                    if !seen.insert(integrate.integration_id) {
                        continue;
                    }
                    tracing::info!(
                        integration_id = %integrate.integration_id,
                        session_id = %integrate.session_id,
                        mode = ?integrate.mode,
                        target = %integrate.target_branch,
                        "integration received"
                    );
                    let (context, slots) = (Arc::clone(context), Arc::clone(&slots));
                    turns.spawn(async move {
                        if let Ok(_slot) = slots.acquire_owned().await {
                            turn::integrate(context, integrate).await;
                        }
                    });
                }
                Job::TurnCancel(cancel) => {
                    if let Some(sender) = running
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(&cancel.run_id)
                    {
                        tracing::info!(run_id = %cancel.run_id, "turn cancelled");
                        let _ = sender.send(true);
                    }
                }
            }
        }
        while turns.try_join_next().is_some() {}
    }
}

struct RunnerAnnouncement {
    runner: RunnerId,
    name: String,
    labels: Vec<String>,
    heartbeat_secs: u32,
    claude: PathBuf,
    codex: PathBuf,
}

/// Announces the runner now and then every heartbeat: matos takes a runner
/// whose announcement is too old for gone.
async fn announce(bus: Bus, announcement: RunnerAnnouncement, mut stopped: watch::Receiver<bool>) {
    let mut every =
        tokio::time::interval(Duration::from_secs(u64::from(announcement.heartbeat_secs)));
    loop {
        tokio::select! {
            _ = stopped.wait_for(|stop| *stop) => return,
            _ = every.tick() => {}
        }
        let (claude, codex) = tokio::join!(
            harness::claude(&announcement.claude),
            harness::codex(&announcement.codex)
        );
        let harnesses = claude.into_iter().chain(codex).collect();
        let event = RunnerEvent::RunnerAnnounced(RunnerAnnounced {
            runner_id: announcement.runner.clone(),
            name: announcement.name.clone(),
            harnesses,
            labels: announcement.labels.clone(),
            heartbeat_secs: announcement.heartbeat_secs,
        });
        if let Err(error) = bus.publish(event, &announcement.runner).await {
            tracing::warn!(%error, "the runner's announcement was not published");
        }
    }
}
