use std::{
    collections::{HashMap, VecDeque},
    sync::OnceLock,
};

use chrono::{DateTime, Utc};
use matos_analytics::{EventRecord, RUN_FINISHED, RUN_STARTED};
use opentelemetry::{
    KeyValue, global,
    metrics::{Counter, Histogram},
};
use uuid::Uuid;

const MAX_TRACKED_RUNS: usize = 10_000;
const RUN_BOUNDARIES: [f64; 12] = [
    1.0, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0, 7200.0, 14400.0,
];

#[derive(Debug, Clone, PartialEq)]
pub struct RunMeasurement {
    pub status: String,
    pub duration_seconds: Option<f64>,
}

#[derive(Debug, Default)]
pub struct RunTracker {
    started: HashMap<Uuid, DateTime<Utc>>,
    order: VecDeque<Uuid>,
}

impl RunTracker {
    pub fn observe(&mut self, record: &EventRecord) -> Option<RunMeasurement> {
        match record.kind.as_str() {
            RUN_STARTED => {
                if self.started.contains_key(&record.run_id) {
                    return None;
                }
                while self.started.len() >= MAX_TRACKED_RUNS {
                    let Some(oldest) = self.order.pop_front() else {
                        break;
                    };
                    self.started.remove(&oldest);
                }
                self.started.insert(record.run_id, record.occurred_at);
                self.order.push_back(record.run_id);
                if self.order.len() > 2 * MAX_TRACKED_RUNS {
                    let started = &self.started;
                    self.order.retain(|id| started.contains_key(id));
                }
                None
            }
            RUN_FINISHED => {
                let duration_seconds = self
                    .started
                    .remove(&record.run_id)
                    .and_then(|started| (record.occurred_at - started).to_std().ok())
                    .map(|elapsed| elapsed.as_secs_f64());
                Some(RunMeasurement {
                    status: record
                        .status
                        .clone()
                        .unwrap_or_else(|| "unknown".to_owned()),
                    duration_seconds,
                })
            }
            _ => None,
        }
    }
}

pub struct ExporterMetrics {
    written: Counter<u64>,
    finished: Counter<u64>,
    duration: Histogram<f64>,
}

impl ExporterMetrics {
    fn shared() -> &'static Self {
        static METRICS: OnceLock<ExporterMetrics> = OnceLock::new();
        METRICS.get_or_init(|| {
            let meter = global::meter("matos-exporter");
            ExporterMetrics {
                written: meter
                    .u64_counter("matos.analytics.events.written")
                    .with_unit("{event}")
                    .with_description("Events written to the analytics dataset")
                    .build(),
                finished: meter
                    .u64_counter("matos.runs.finished")
                    .with_unit("{run}")
                    .with_description("Runs that reached a terminal status")
                    .build(),
                duration: meter
                    .f64_histogram("matos.run.duration")
                    .with_unit("s")
                    .with_description("Time between a run's start and its end")
                    .with_boundaries(RUN_BOUNDARIES.to_vec())
                    .build(),
            }
        })
    }

    pub fn events_written(count: usize) {
        Self::shared().written.add(count as u64, &[]);
    }

    pub fn run_finished(measurement: &RunMeasurement) {
        let metrics = Self::shared();
        let status = [KeyValue::new("status", measurement.status.clone())];
        metrics.finished.add(1, &status);
        if let Some(seconds) = measurement.duration_seconds {
            metrics.duration.record(seconds, &status);
        }
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeDelta;

    use super::*;

    fn record(kind: &str, run_id: Uuid, at: DateTime<Utc>, status: Option<&str>) -> EventRecord {
        EventRecord {
            event_id: Uuid::now_v7(),
            kind: kind.to_owned(),
            organization_id: Uuid::nil(),
            run_id,
            occurred_at: at,
            initiated_by: None,
            seq: None,
            step_kind: None,
            agent: None,
            model: None,
            input_tokens: None,
            output_tokens: None,
            cost_micros: None,
            latency_ms: None,
            status: status.map(str::to_owned),
            failure: None,
        }
    }

    #[test]
    fn a_full_tracker_forgets_the_oldest_start_and_keeps_the_new_one() {
        let mut tracker = RunTracker::default();
        let at = Utc::now();
        let first = Uuid::now_v7();
        tracker.observe(&record(RUN_STARTED, first, at, None));
        for _ in 1..MAX_TRACKED_RUNS {
            tracker.observe(&record(RUN_STARTED, Uuid::now_v7(), at, None));
        }
        let newest = Uuid::now_v7();
        tracker.observe(&record(RUN_STARTED, newest, at, None));

        let forgotten = tracker.observe(&record(RUN_FINISHED, first, at, Some("succeeded")));
        let kept = tracker.observe(&record(RUN_FINISHED, newest, at, Some("succeeded")));

        assert_eq!(forgotten.and_then(|m| m.duration_seconds), None);
        assert_eq!(kept.and_then(|m| m.duration_seconds), Some(0.0));
        assert!(tracker.order.len() <= 2 * MAX_TRACKED_RUNS);
    }

    #[test]
    fn a_finished_run_carries_its_status_and_duration() {
        let run = Uuid::now_v7();
        let start = Utc::now();
        let mut tracker = RunTracker::default();
        assert_eq!(
            tracker.observe(&record(RUN_STARTED, run, start, None)),
            None
        );
        let measurement = tracker
            .observe(&record(
                RUN_FINISHED,
                run,
                start + TimeDelta::seconds(12),
                Some("succeeded"),
            ))
            .unwrap();
        assert_eq!(measurement.status, "succeeded");
        assert_eq!(measurement.duration_seconds, Some(12.0));
    }

    #[test]
    fn a_run_without_a_known_start_has_no_duration() {
        let mut tracker = RunTracker::default();
        let measurement = tracker
            .observe(&record(
                RUN_FINISHED,
                Uuid::now_v7(),
                Utc::now(),
                Some("failed"),
            ))
            .unwrap();
        assert_eq!(measurement.status, "failed");
        assert_eq!(measurement.duration_seconds, None);
    }

    #[test]
    fn other_events_measure_nothing() {
        let mut tracker = RunTracker::default();
        assert_eq!(
            tracker.observe(&record(
                "run.step_finished",
                Uuid::now_v7(),
                Utc::now(),
                None
            )),
            None
        );
    }
}
