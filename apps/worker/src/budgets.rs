use std::time::Duration;

use chrono::Utc;
use matos_core::MatosUseCase;
use tokio::sync::watch;

const SWEEP_EVERY: Duration = Duration::from_secs(60);

/// Raises the budget alerts and releases the holds of runs that ended without
/// recording their steps.
pub struct BudgetSweeper {
    usecase: MatosUseCase,
}

impl BudgetSweeper {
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
        match self.usecase.sweep_budgets(Utc::now()).await {
            Ok(done) if done.released == 0 && done.alerts == 0 => {}
            Ok(done) => {
                tracing::info!(
                    released = done.released,
                    alerts = done.alerts,
                    "budgets swept"
                );
            }
            Err(error) => tracing::warn!(%error, "the budget sweep failed"),
        }
    }
}
