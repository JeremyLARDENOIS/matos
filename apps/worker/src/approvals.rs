use std::time::Duration;

use chrono::Utc;
use matos_core::MatosUseCase;
use tokio::sync::watch;

const SWEEP_EVERY: Duration = Duration::from_secs(60);

/// Marks `expired` the approvals nobody decided in time.
pub struct ApprovalSweeper {
    usecase: MatosUseCase,
}

impl ApprovalSweeper {
    pub fn new(usecase: MatosUseCase) -> Self {
        Self { usecase }
    }

    pub async fn run(self, mut stopped: watch::Receiver<bool>) {
        let mut every = tokio::time::interval(SWEEP_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = stopped.wait_for(|stop| *stop) => break,
                _ = every.tick() => self.sweep().await,
            }
        }
    }

    pub async fn sweep(&self) {
        match self.usecase.sweep_approvals(Utc::now()).await {
            Ok(0) => {}
            Ok(expired) => tracing::info!(expired, "pending approvals expired"),
            Err(error) => tracing::warn!(%error, "the approval sweep failed"),
        }
    }
}
