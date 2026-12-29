use std::time::Duration;

use matos_core::{
    MatosUseCase, domain::notification::ports::NotificationSender,
    infrastructure::notification::NotificationChannels,
};
use tokio::sync::watch;

const TICK_EVERY: Duration = Duration::from_secs(5);
const BATCH: i64 = 200;
/// How old an outbox event must be before the planner reads it, so a
/// transaction committing a little after minting its event ids is not skipped.
const SETTLE_SECS: i64 = 5;

/// Turns what waits for members into emails and Slack messages, and sends
/// them. The planner's cursor is locked per batch and deliveries are claimed
/// with `SKIP LOCKED`, so several workers can run it side by side.
pub struct Notifier {
    usecase: MatosUseCase,
    channels: NotificationChannels,
}

fn drained(read: usize) -> bool {
    i64::try_from(read).unwrap_or(i64::MAX) < BATCH
}

impl Notifier {
    pub fn new(usecase: MatosUseCase, channels: NotificationChannels) -> Self {
        Self { usecase, channels }
    }

    pub async fn run(self, mut stopped: watch::Receiver<bool>) {
        let mut every = tokio::time::interval(TICK_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = stopped.wait_for(|stop| *stop) => break,
                _ = every.tick() => {
                    self.plan().await;
                    self.deliver().await;
                }
            }
        }
    }

    async fn plan(&self) {
        let channels = self.channels.channels();
        loop {
            match self
                .usecase
                .plan_notifications(channels, BATCH, SETTLE_SECS)
                .await
            {
                Ok(read) if drained(read) => return,
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, "the notification planner failed");
                    return;
                }
            }
        }
    }

    async fn deliver(&self) {
        loop {
            match self
                .usecase
                .deliver_notifications(&self.channels, BATCH)
                .await
            {
                Ok(tried) if drained(tried) => return,
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, "the notifications were not delivered");
                    return;
                }
            }
        }
    }
}
