//! The API's side of the runners (`AGENT_EXECUTOR=runner`): it reads what
//! they report on `runner.events` and keeps the runs, their threads and the
//! sessions up to date, and it fails the turns no runner takes care of.

use std::{collections::HashMap, future::Future, sync::Arc, time::Duration};

use chrono::Utc;
use matos_bus_iggy::runner::{RunnerEventBatch, RunnerEvents};
use matos_common::{CoreError, RunId};
use matos_core::{
    FinishedTurn, MatosUseCase, QueuedTurn,
    domain::{
        run::stream::RunStreamNotice,
        runner::turn::{TurnEventEffect, effect_of},
    },
};
use matos_handlers::Runners;
use matos_runner_protocol::{Envelope, Job, RunnerEvent, TurnEvent};
use tokio::task::JoinHandle;

/// The API's durable consumer group on `runner.events`.
pub const CONSUMER_GROUP: &str = "api-runner-events";
const POLL_EVERY: Duration = Duration::from_millis(250);
const LIVENESS_EVERY: Duration = Duration::from_secs(10);
const BATCH: u32 = 100;

pub fn spawn_until(
    usecase: MatosUseCase,
    runners: Arc<Runners>,
    events: RunnerEvents,
    stop: impl Future<Output = ()> + Send + 'static,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut consumer = Consumer {
            usecase,
            runners,
            positions: HashMap::new(),
        };
        consumer.run(events, stop).await;
    })
}

struct Consumer {
    usecase: MatosUseCase,
    runners: Arc<Runners>,
    /// Where each going turn's thread stands, for its live text.
    positions: HashMap<RunId, (uuid::Uuid, i64)>,
}

/// Whether an event was dealt with, or must be read again.
enum Handled {
    Done,
    Retry(CoreError),
}

impl Consumer {
    async fn run(&mut self, mut events: RunnerEvents, stop: impl Future<Output = ()>) {
        tokio::pin!(stop);
        let mut poll = tokio::time::interval(POLL_EVERY);
        poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut liveness = tokio::time::interval(LIVENESS_EVERY);
        liveness.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                () = &mut stop => break,
                _ = poll.tick() => self.consume(&mut events).await,
                _ = liveness.tick() => self.check_liveness().await,
            }
        }
        if let Err(error) = events.close().await {
            tracing::warn!(%error, "leaving the runner events group failed");
        }
    }

    async fn consume(&mut self, events: &mut RunnerEvents) {
        let batches = match events.poll(BATCH).await {
            Ok(batches) => batches,
            Err(error) => {
                tracing::warn!(%error, "polling the runner events failed");
                return;
            }
        };
        for batch in batches {
            if self.handle_batch(&batch).await
                && let Err(error) = events.commit(&batch).await
            {
                tracing::warn!(%error, "committing the runner events failed");
            }
        }
    }

    /// Handles a partition's events in order; `false` stops at the first one
    /// to read again, leaving the batch uncommitted.
    async fn handle_batch(&mut self, batch: &RunnerEventBatch) -> bool {
        for event in &batch.events {
            if let Handled::Retry(error) = self.handle(event).await {
                tracing::warn!(%error, message_id = %event.message_id, "a runner event is read again later");
                return false;
            }
        }
        true
    }

    async fn handle(&mut self, envelope: &Envelope<RunnerEvent>) -> Handled {
        let result = match &envelope.body {
            RunnerEvent::RunnerAnnounced(announced) => {
                // A replayed announcement keeps its own time: a runner gone
                // since must not look online.
                let seen = envelope.sent_at.min(Utc::now());
                self.usecase
                    .record_runner_announcement(announced.clone(), seen)
                    .await
                    .map(drop)
            }
            RunnerEvent::TurnAccepted(accepted) => {
                self.usecase.accept_runner_turn(accepted).await.map(drop)
            }
            RunnerEvent::SessionStarted(started) => {
                self.usecase.record_cli_session(started).await.map(drop)
            }
            RunnerEvent::TurnEvent(event) => self.turn_event(event).await,
            RunnerEvent::TurnLimited(limited) => {
                match self.usecase.record_turn_limited(limited).await {
                    Ok(notice) => {
                        self.publish(notice.into_iter().collect()).await;
                        Ok(())
                    }
                    Err(error) => Err(error),
                }
            }
            RunnerEvent::SessionIntegrated(integrated) => {
                match self.usecase.finish_session_integration(integrated).await {
                    Ok(Some(done)) => {
                        if let Err(error) = self.usecase.comment_integration(&done).await {
                            tracing::warn!(session_id = %done.session.id, %error, "the integration's comment was not posted");
                        }
                        Ok(())
                    }
                    Ok(None) => Ok(()),
                    Err(error) => Err(error),
                }
            }
            RunnerEvent::TurnFinished(finished) => {
                self.positions.remove(&RunId(finished.run_id));
                match self
                    .usecase
                    .finish_runner_turn(finished, &self.runners.settings)
                    .await
                {
                    Ok(Some(done)) => {
                        self.after_turn(&done).await;
                        Ok(())
                    }
                    Ok(None) => Ok(()),
                    Err(error) => Err(error),
                }
            }
        };
        match result {
            Ok(()) => Handled::Done,
            Err(error @ CoreError::Database(_)) => Handled::Retry(error),
            Err(error) => {
                tracing::warn!(%error, message_id = %envelope.message_id, "a runner event was dropped");
                Handled::Done
            }
        }
    }

    async fn turn_event(&mut self, event: &TurnEvent) -> Result<(), CoreError> {
        let run_id = RunId(event.run_id);
        match effect_of(&event.event) {
            TurnEventEffect::Skip => Ok(()),
            TurnEventEffect::Live(text) => {
                let (org, after) = match self.positions.get(&run_id) {
                    Some(position) => *position,
                    None => match self.usecase.runner_turn_position(run_id).await? {
                        Some(position) => {
                            let found = (position.organization_id.0, position.last_seq);
                            self.positions.insert(run_id, found);
                            found
                        }
                        None => return Ok(()),
                    },
                };
                self.publish(RunStreamNotice::deltas(run_id.0, org, after, &text))
                    .await;
                Ok(())
            }
            TurnEventEffect::Store(_) => {
                let Some(notice) = self.usecase.record_runner_turn_event(event).await? else {
                    return Ok(());
                };
                if let RunStreamNotice::Events { org, last, .. } = &notice {
                    let position = self.positions.entry(run_id).or_insert((*org, 0));
                    position.1 = position.1.max(*last);
                }
                self.publish(vec![notice]).await;
                Ok(())
            }
        }
    }

    /// The card comment, then the next turn: a person's reply first, else
    /// what the review loop calls for.
    async fn after_turn(&self, done: &FinishedTurn) {
        self.publish(done.notice.clone().into_iter().collect())
            .await;
        if let Err(error) = self.usecase.comment_finished_turn(done).await {
            tracing::warn!(run_id = %done.run.id, %error, "the turn's comment was not posted");
        }
        match self
            .usecase
            .start_runner_turn_on_reply(&done.run, &self.runners.settings)
            .await
        {
            Ok(Some(queued)) => {
                self.send(queued).await;
                return;
            }
            Ok(None) => {}
            Err(error) => {
                tracing::info!(run_id = %done.run.id, %error, "the reply did not start a next turn");
            }
        }
        if done.next.is_none() {
            return;
        }
        match self
            .usecase
            .continue_review_loop(done, &self.runners.settings)
            .await
        {
            Ok(Some(queued)) => self.send(queued).await,
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(run_id = %done.run.id, %error, "the review loop did not go on");
            }
        }
    }

    async fn send(&self, queued: QueuedTurn) {
        if let Err(error) = self.runners.jobs.send(Job::TurnStart(queued.turn)).await {
            tracing::warn!(run_id = %queued.run_id, %error, "the next turn did not reach its runner; the liveness check fails it");
        }
    }

    /// Fails the turns no runner took in time and those whose runner went
    /// silent, and tells the runner to stop them should it come back.
    async fn check_liveness(&mut self) {
        let stale = match self.usecase.stale_runner_turns(Utc::now()).await {
            Ok(stale) => stale,
            Err(error) => {
                tracing::warn!(%error, "checking the runners' turns failed");
                return;
            }
        };
        for turn in stale {
            match self.usecase.fail_runner_turn(&turn).await {
                Ok(notice) => {
                    tracing::warn!(run_id = %turn.run_id, reason = %turn.reason, "a runner turn failed");
                    self.positions.remove(&turn.run_id);
                    self.publish(notice.into_iter().collect()).await;
                    self.runners
                        .cancel(&self.usecase, turn.organization_id, turn.run_id)
                        .await;
                }
                Err(error) => {
                    tracing::warn!(run_id = %turn.run_id, %error, "failing a stale runner turn failed");
                }
            }
        }
    }

    async fn publish(&self, notices: Vec<RunStreamNotice>) {
        if notices.is_empty() {
            return;
        }
        if let Err(error) = self.usecase.publish_run_stream(&notices).await {
            tracing::warn!(%error, "publishing the run stream failed");
        }
    }
}
