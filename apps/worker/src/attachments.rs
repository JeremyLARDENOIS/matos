use std::time::Duration;

use matos_core::MatosUseCase;
use tokio::sync::watch;

const TICK_EVERY: Duration = Duration::from_secs(300);

pub struct AttachmentSweeper {
    usecase: MatosUseCase,
}

impl AttachmentSweeper {
    pub fn new(usecase: MatosUseCase) -> Self {
        Self { usecase }
    }

    pub async fn run(self, mut stopped: watch::Receiver<bool>) {
        let mut every = tokio::time::interval(TICK_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = stopped.wait_for(|stop| *stop) => break,
                _ = every.tick() => self.sweep().await,
            }
        }
    }

    async fn sweep(&self) {
        match self
            .usecase
            .sweep_free_attachments(MatosUseCase::free_attachment_lifetime())
            .await
        {
            Ok(0) => {}
            Ok(removed) => tracing::info!(removed, "free attachments swept"),
            Err(error) => tracing::warn!(%error, "the attachment sweep failed"),
        }
    }
}
