mod batcher;
mod metrics;

use std::time::{Duration, Instant};

use anyhow::Context;
use clap::Parser;
use matos_analytics::{AnalyticsArgs, Dataset, EventRecord, ParquetEventWriter};
use matos_args::{AttachmentArgs, HealthArgs, LogArgs, ObservabilityArgs};
use matos_bus_iggy::{IggyArgs, IggyEventBus, Offsets};
use matos_events::Topic;
use tokio::{net::TcpListener, sync::watch};

use crate::{
    batcher::Batcher,
    metrics::{ExporterMetrics, RunTracker},
};

const CONSUMER_GROUP: &str = "analytics-exporter";
const POLL_BATCH: u32 = 200;
const IDLE: Duration = Duration::from_secs(1);
const RETRY: Duration = Duration::from_secs(2);

#[derive(Debug, Parser)]
#[command(name = "matos-exporter", version)]
struct Args {
    #[command(flatten)]
    iggy: IggyArgs,
    #[command(flatten)]
    analytics: AnalyticsArgs,
    #[command(flatten)]
    attachments: AttachmentArgs,
    #[arg(
        long = "analytics-flush-events",
        env = "ANALYTICS_FLUSH_EVENTS",
        default_value_t = 500
    )]
    flush_events: usize,
    #[arg(
        long = "analytics-flush-secs",
        env = "ANALYTICS_FLUSH_SECS",
        default_value_t = 30
    )]
    flush_secs: u64,
    #[command(flatten)]
    health: HealthArgs,
    #[command(flatten)]
    log: LogArgs,
    #[command(flatten)]
    observability: ObservabilityArgs,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let args = Args::parse();
    let _telemetry = matos_telemetry::init("matos-exporter", &args.log, &args.observability)?;

    let s3 = args.attachments.s3().map_err(anyhow::Error::msg)?;
    let writer = ParquetEventWriter::new(Dataset::parse(&args.analytics.uri, s3.as_ref())?);
    let bus = IggyEventBus::connect(&args.iggy)
        .await
        .context("connecting to iggy")?;
    let mut batcher = Batcher::new(args.flush_events, Duration::from_secs(args.flush_secs));
    let mut unflushed = Offsets::default();
    let mut runs = RunTracker::default();

    let (stop, mut stopped) = watch::channel(false);
    tokio::spawn(async move {
        matos_telemetry::shutdown_signal().await;
        let _ = stop.send(true);
    });
    let health = match args.health.port {
        Some(port) => {
            let listener = TcpListener::bind((args.health.host.as_str(), port))
                .await
                .context("binding the health port")?;
            tracing::info!(addr = %listener.local_addr()?, "health server listening");
            let probe = bus.clone();
            let mut health_stopped = stopped.clone();
            Some(tokio::spawn(matos_telemetry::serve_health(
                listener,
                move || {
                    let bus = probe.clone();
                    async move { bus.ping().await.is_ok() }
                },
                async move {
                    let _ = health_stopped.wait_for(|stop| *stop).await;
                },
            )))
        }
        None => None,
    };
    tracing::info!(
        uri = %args.analytics.uri,
        flush_events = args.flush_events,
        flush_secs = args.flush_secs,
        "exporter started"
    );

    while !*stopped.borrow() {
        let idle = match bus.poll(Topic::Runs, CONSUMER_GROUP, POLL_BATCH).await {
            Ok(polled) => {
                let now = Instant::now();
                let idle = polled.envelopes.is_empty();
                for envelope in &polled.envelopes {
                    match EventRecord::from_envelope(envelope) {
                        Ok(Some(record)) => {
                            if let Some(measurement) = runs.observe(&record) {
                                ExporterMetrics::run_finished(&measurement);
                            }
                            batcher.push(record, now);
                        }
                        Ok(None) => {}
                        Err(error) => {
                            tracing::warn!(%error, event_id = %envelope.id, kind = %envelope.kind, "skipping malformed event");
                        }
                    }
                }
                unflushed.merge(polled.offsets);
                idle
            }
            Err(error) => {
                tracing::warn!(%error, "polling failed, retrying");
                tokio::select! {
                    _ = tokio::time::sleep(RETRY) => {}
                    _ = stopped.changed() => {}
                }
                false
            }
        };
        if batcher.is_due(Instant::now()) && flush(&mut batcher, &writer).await {
            commit(&bus, &mut unflushed).await;
        }
        if idle {
            tokio::select! {
                _ = tokio::time::sleep(IDLE) => {}
                _ = stopped.changed() => {}
            }
        }
    }

    tracing::info!(buffered = batcher.len(), "exporter stopping");
    if flush(&mut batcher, &writer).await {
        commit(&bus, &mut unflushed).await;
    }
    if let Some(health) = health {
        match health.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!(%error, "health server failed"),
            Err(error) => tracing::warn!(%error, "health server task failed"),
        }
    }
    Ok(())
}

async fn commit(bus: &IggyEventBus, unflushed: &mut Offsets) {
    if unflushed.is_empty() {
        return;
    }
    match bus.commit(Topic::Runs, CONSUMER_GROUP, unflushed).await {
        Ok(()) => *unflushed = Offsets::default(),
        Err(error) => tracing::warn!(%error, "committing exported offsets failed"),
    }
}

/// Writes the buffered events; true when nothing is left buffered.
async fn flush(batcher: &mut Batcher, writer: &ParquetEventWriter) -> bool {
    if batcher.is_empty() {
        return true;
    }
    let records = batcher.take();
    match writer.write(&records).await {
        Ok(files) => {
            tracing::info!(
                events = records.len(),
                files = files.len(),
                "flushed to parquet"
            );
            ExporterMetrics::events_written(records.len());
            for file in &files {
                tracing::debug!(file = %file, "parquet file written");
            }
            true
        }
        Err(error) => {
            tracing::error!(%error, events = records.len(), "flush failed, keeping the events for the next attempt");
            batcher.restore(records, Instant::now());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::Args;

    #[test]
    fn the_command_line_definition_is_valid() {
        Args::command().debug_assert();
    }
}
