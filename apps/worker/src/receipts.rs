use std::time::Duration;

use chrono::Utc;
use matos_core::{MatosUseCase, domain::receipt::RECEIPT_TTL};
use tokio::sync::watch;

const PURGE_EVERY: Duration = Duration::from_secs(60 * 60);

/// Deletes the command receipts old enough to no longer count.
pub struct ReceiptSweeper {
    usecase: MatosUseCase,
}

impl ReceiptSweeper {
    pub fn new(usecase: MatosUseCase) -> Self {
        Self { usecase }
    }

    pub async fn run(self, mut stopped: watch::Receiver<bool>) {
        let mut every = tokio::time::interval(PURGE_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = stopped.wait_for(|stop| *stop) => break,
                _ = every.tick() => self.purge().await,
            }
        }
    }

    async fn purge(&self) {
        match self.usecase.purge_receipts(Utc::now() - RECEIPT_TTL).await {
            Ok(0) => {}
            Ok(purged) => tracing::info!(purged, "command receipts purged"),
            Err(error) => tracing::warn!(%error, "the command receipt purge failed"),
        }
    }
}
