use std::{sync::OnceLock, time::Duration};

use chrono::{DateTime, Utc};
use matos_common::CoreError;
use opentelemetry::{
    global,
    metrics::{Counter, Histogram},
};
use sqlx::{PgPool, postgres::PgListener};

use super::postgres::{OUTBOX_CHANNEL, claim_pending, mark_published};
use crate::{domain::event::ports::EventBus, infrastructure::postgres::map_sqlx_error};

#[derive(Debug, Clone)]
pub struct OutboxRelayConfig {
    pub batch_size: i64,
    /// Fallback when a notification is missed: a missed `NOTIFY` costs at most
    /// this delay, never an event.
    pub poll_interval: Duration,
    pub retry_delay: Duration,
}

impl Default for OutboxRelayConfig {
    fn default() -> Self {
        Self {
            batch_size: 100,
            poll_interval: Duration::from_secs(2),
            retry_delay: Duration::from_secs(1),
        }
    }
}

struct RelayMetrics {
    published: Counter<u64>,
    lag: Histogram<f64>,
}

fn metrics() -> &'static RelayMetrics {
    static METRICS: OnceLock<RelayMetrics> = OnceLock::new();
    METRICS.get_or_init(|| {
        let meter = global::meter("matos-outbox");
        RelayMetrics {
            published: meter
                .u64_counter("matos.outbox.published")
                .with_unit("{event}")
                .with_description("Outbox events published to the bus")
                .build(),
            lag: meter
                .f64_histogram("matos.outbox.lag")
                .with_unit("s")
                .with_description("Delay between an event's creation and its publication")
                .with_boundaries(LAG_BOUNDARIES.to_vec())
                .build(),
        }
    })
}

const LAG_BOUNDARIES: [f64; 12] = [
    0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0, 60.0, 300.0,
];

fn lag_seconds(occurred_at: DateTime<Utc>, published_at: DateTime<Utc>) -> f64 {
    (published_at - occurred_at)
        .to_std()
        .map_or(0.0, |lag| lag.as_secs_f64())
}

/// Publishes committed outbox events to the bus, then stamps them. A crash
/// between the two republishes the batch: delivery is at least once.
pub struct OutboxRelay<B> {
    pool: PgPool,
    bus: B,
    config: OutboxRelayConfig,
}

impl<B: EventBus> OutboxRelay<B> {
    pub fn new(pool: PgPool, bus: B, config: OutboxRelayConfig) -> Self {
        Self { pool, bus, config }
    }

    pub async fn run(self, shutdown: impl Future<Output = ()>) -> Result<(), CoreError> {
        let mut listener = PgListener::connect_with(&self.pool)
            .await
            .map_err(map_sqlx_error)?;
        listener
            .listen(OUTBOX_CHANNEL)
            .await
            .map_err(map_sqlx_error)?;
        tokio::pin!(shutdown);

        loop {
            match self.publish_pending().await {
                Ok(published) if published as i64 == self.config.batch_size => continue,
                Ok(_) => {}
                Err(error) => {
                    tracing::warn!(%error, "outbox relay failed, retrying");
                    tokio::select! {
                        () = &mut shutdown => return Ok(()),
                        () = tokio::time::sleep(self.config.retry_delay) => continue,
                    }
                }
            }
            tokio::select! {
                () = &mut shutdown => return Ok(()),
                notification = listener.recv() => {
                    if let Err(error) = notification {
                        tracing::warn!(%error, "outbox listener lost its connection");
                    }
                }
                () = tokio::time::sleep(self.config.poll_interval) => {}
            }
        }
    }

    /// Publishes one batch; returns how many events it published.
    #[tracing::instrument(skip_all, err)]
    pub async fn publish_pending(&self) -> Result<usize, CoreError> {
        let mut tx = self.pool.begin().await.map_err(map_sqlx_error)?;
        let batch = claim_pending(&mut tx, self.config.batch_size).await?;
        if batch.is_empty() {
            return Ok(0);
        }
        let (ids, envelopes): (Vec<_>, Vec<_>) = batch.into_iter().unzip();
        self.bus.publish(&envelopes).await?;
        mark_published(&mut tx, &ids).await?;
        tx.commit().await.map_err(map_sqlx_error)?;
        let metrics = metrics();
        let published_at = Utc::now();
        metrics.published.add(envelopes.len() as u64, &[]);
        for envelope in &envelopes {
            metrics
                .lag
                .record(lag_seconds(envelope.occurred_at, published_at), &[]);
        }
        tracing::debug!(count = ids.len(), "outbox events published");
        Ok(ids.len())
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;

    #[test]
    fn the_lag_is_the_time_between_creation_and_publication() {
        let created = Utc::now();
        let lag = lag_seconds(created, created + TimeDelta::milliseconds(2500));
        assert!((lag - 2.5).abs() < 1e-9);
    }

    #[test]
    fn a_clock_skew_never_yields_a_negative_lag() {
        let created = Utc::now();
        assert_eq!(lag_seconds(created, created - TimeDelta::seconds(3)), 0.0);
    }
}
