use std::time::Duration;

use chrono::Utc;
use matos_core::MatosUseCase;
use matos_github::GithubApps;
use tokio::sync::watch;

const TICK_EVERY: Duration = Duration::from_secs(30);
/// GitHub deliveries wait less: a pull request is reviewed while it is fresh.
const GITHUB_TICK_EVERY: Duration = Duration::from_secs(5);
const BATCH: i64 = 20;

/// Starts the routines' due passages and those of the queued GitHub
/// deliveries. Each tick claims its triggers or deliveries with
/// `FOR UPDATE SKIP LOCKED` in the same transaction that moves them on, so
/// several workers can run it side by side without running a passage twice.
pub struct RoutineScheduler {
    usecase: MatosUseCase,
    /// Comments the issues and pull requests of GitHub passages; `None`
    /// when the GitHub client could not be built.
    github: Option<GithubApps>,
    console_url: Option<String>,
}

impl RoutineScheduler {
    pub fn new(
        usecase: MatosUseCase,
        github: Option<GithubApps>,
        console_url: Option<String>,
    ) -> Self {
        Self {
            usecase,
            github,
            console_url,
        }
    }

    pub async fn run(self, mut stopped: watch::Receiver<bool>) {
        let mut every = tokio::time::interval(TICK_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut github = tokio::time::interval(GITHUB_TICK_EVERY);
        github.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = stopped.wait_for(|stop| *stop) => break,
                _ = every.tick() => self.drain().await,
                _ = github.tick() => {
                    self.drain_github().await;
                    self.drain_replies().await;
                }
            }
        }
    }

    async fn drain_replies(&self) {
        let Some(github) = &self.github else {
            return;
        };
        loop {
            match self
                .usecase
                .reply_github_passages(github, self.console_url.as_deref(), Utc::now(), BATCH)
                .await
            {
                Ok(claimed) => {
                    if i64::try_from(claimed).unwrap_or(i64::MAX) < BATCH {
                        return;
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "the GitHub replies tick failed");
                    return;
                }
            }
        }
    }

    async fn drain_github(&self) {
        loop {
            match self.usecase.tick_github_events(Utc::now(), BATCH).await {
                Ok(claimed) => {
                    if claimed > 0 {
                        tracing::info!(deliveries = claimed, "GitHub deliveries handled");
                    }
                    if i64::try_from(claimed).unwrap_or(i64::MAX) < BATCH {
                        return;
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "the GitHub deliveries tick failed");
                    return;
                }
            }
        }
    }

    /// Ticks until a tick leaves work for the next one no more.
    async fn drain(&self) {
        loop {
            match self.usecase.tick_routines(Utc::now(), BATCH).await {
                Ok(runs) => {
                    if !runs.is_empty() {
                        tracing::info!(passages = runs.len(), "routine passages started");
                    }
                    if i64::try_from(runs.len()).unwrap_or(i64::MAX) < BATCH {
                        return;
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "the routine scheduler tick failed");
                    return;
                }
            }
        }
    }
}
