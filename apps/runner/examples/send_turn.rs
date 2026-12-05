//! Sends one turn to a runner and prints what it reports, until the turn
//! ends: a way to try a runner before matos's api drives it.
//!
//! ```sh
//! cargo run -p matos-runner --example send_turn -- \
//!     --runner-id poste-local --repository /path/to/repo.git \
//!     --prompt "Crée hello.txt contenant bonjour, puis commite-le"
//! ```
//!
//! Pass `--session-id` with the id it printed to send a next turn of the
//! same session, and `--harness codex` to run it with Codex.

use std::{str::FromStr, time::Duration};

use anyhow::Context as _;
use clap::Parser;
use iggy::prelude::*;
use matos_runner::bus::BusArgs;
use matos_runner_protocol::{
    EVENTS_TOPIC, Envelope, Harness, JOBS_TOPIC, Job, Limits, RunnerEvent, RunnerId, TurnCancel,
    TurnRole, TurnStart, Workspace,
};
use uuid::Uuid;

#[derive(Parser)]
struct Args {
    #[arg(long)]
    runner_id: String,
    #[arg(long)]
    repository: String,
    #[arg(long, default_value = "main")]
    base_branch: String,
    #[arg(long)]
    prompt: String,
    /// The CLI that runs the turn: `claude` or `codex`.
    #[arg(long, default_value = "claude")]
    harness: String,
    /// Unset, the CLI's own default model.
    #[arg(long)]
    model: Option<String>,
    /// A session to continue; unset, a new one.
    #[arg(long)]
    session_id: Option<Uuid>,
    #[arg(long, default_value_t = 600)]
    deadline_secs: u32,
    /// Cancels the turn this many seconds after sending it.
    #[arg(long)]
    cancel_after_secs: Option<u64>,
    #[command(flatten)]
    bus: BusArgs,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    let runner = RunnerId::try_from(args.runner_id.clone())?;
    let harness: Harness = serde_json::from_value(serde_json::Value::String(args.harness.clone()))
        .context("--harness is claude or codex")?;
    let session_id = args.session_id.unwrap_or_else(Uuid::now_v7);
    let run_id = Uuid::now_v7();

    let client = IggyClient::builder()
        .with_tcp()
        .with_server_address(args.bus.address.clone())
        .build()?;
    client.connect().await?;
    client
        .login_user(&args.bus.username, &args.bus.password)
        .await?;
    let stream = Identifier::from_str(&args.bus.stream)?;
    let events = Identifier::from_str(EVENTS_TOPIC)?;

    // Read the events from now on, before the turn can produce any.
    let group = format!("send-turn-{run_id}");
    client
        .create_consumer_group(&stream, &events, &group)
        .await
        .context("creating a consumer group")?;
    let group_id = Identifier::from_str(&group)?;
    client
        .join_consumer_group(&stream, &events, &group_id)
        .await?;
    let consumer = Consumer::group(group_id.clone());
    for _ in 0..args.bus.partitions.max(1) {
        client
            .poll_messages(
                &stream,
                &events,
                None,
                &consumer,
                &PollingStrategy::last(),
                1,
                true,
            )
            .await?;
    }

    let job = Envelope::new(Job::TurnStart(TurnStart {
        run_id,
        session_id,
        runner_id: runner.clone(),
        harness,
        model: args.model,
        workspace: Workspace {
            repository: args.repository,
            base_branch: args.base_branch,
            branch: format!("matos/{}", &session_id.simple().to_string()[..8]),
        },
        cli_session_id: None,
        prompt: args.prompt,
        instructions: None,
        limits: Limits {
            deadline_secs: args.deadline_secs,
        },
        push: false,
        role: TurnRole::Author,
    }));
    let message = IggyMessage::builder()
        .id(job.message_id.as_u128())
        .payload(job.encode()?.into())
        .build()?;
    client
        .send_messages(
            &stream,
            &Identifier::from_str(JOBS_TOPIC)?,
            &Partitioning::messages_key(session_id.as_bytes())?,
            &mut [message],
        )
        .await?;
    println!("session {session_id}, turn {run_id} sent");
    let cancel_at = args
        .cancel_after_secs
        .map(|secs| tokio::time::Instant::now() + Duration::from_secs(secs));
    let mut cancelled = false;

    loop {
        if !cancelled && cancel_at.is_some_and(|at| tokio::time::Instant::now() >= at) {
            cancelled = true;
            let cancel = Envelope::new(Job::TurnCancel(TurnCancel {
                run_id,
                session_id,
                runner_id: runner.clone(),
            }));
            let mut message = [IggyMessage::builder()
                .id(cancel.message_id.as_u128())
                .payload(cancel.encode()?.into())
                .build()?];
            client
                .send_messages(
                    &stream,
                    &Identifier::from_str(JOBS_TOPIC)?,
                    &Partitioning::messages_key(session_id.as_bytes())?,
                    &mut message,
                )
                .await?;
            println!("turn {run_id} cancelled");
        }
        let mut seen = false;
        for _ in 0..args.bus.partitions.max(1) {
            let polled = client
                .poll_messages(
                    &stream,
                    &events,
                    None,
                    &consumer,
                    &PollingStrategy::next(),
                    50,
                    true,
                )
                .await?;
            for message in &polled.messages {
                seen = true;
                let Ok(event) = Envelope::<RunnerEvent>::decode(&message.payload) else {
                    continue;
                };
                if event.body.session_id() != Some(session_id) {
                    continue;
                }
                println!("{}", serde_json::to_string(&event.body)?);
                if matches!(&event.body, RunnerEvent::TurnFinished(finished) if finished.run_id == run_id)
                {
                    client
                        .delete_consumer_group(&stream, &events, &group_id)
                        .await?;
                    return Ok(());
                }
            }
        }
        if !seen {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
    }
}
