//! The runners' topics: matos sends them jobs and reads their events, in
//! the runner protocol's own envelope.

use matos_runner_protocol::{EVENTS_TOPIC, Envelope, JOBS_TOPIC, Job, RunnerEvent};

use crate::{
    BusError, IggyArgs,
    raw::{RawBatch, RawBus, RawSubscription},
};

/// Sends jobs to the runners on [`JOBS_TOPIC`].
#[derive(Clone)]
pub struct RunnerJobs {
    bus: RawBus,
}

impl RunnerJobs {
    /// The bus, with both runner topics created unless they exist.
    pub async fn connect(args: &IggyArgs) -> Result<Self, BusError> {
        Ok(Self {
            bus: RawBus::connect(args, &[JOBS_TOPIC, EVENTS_TOPIC]).await?,
        })
    }

    /// A job goes to the partition of its session: a session's jobs stay in
    /// order, a cancel after the start it stops.
    pub async fn send(&self, job: Job) -> Result<(), BusError> {
        let key = job.session_id();
        let envelope = Envelope::new(job);
        let payload = envelope
            .encode()
            .map_err(|error| BusError::Publish(error.to_string()))?;
        self.bus
            .publish(
                JOBS_TOPIC,
                key.as_bytes(),
                envelope.message_id.as_u128(),
                payload,
            )
            .await
    }

    /// Reads the runners' events as `group`.
    pub async fn events(&self, group: &str) -> Result<RunnerEvents, BusError> {
        Ok(RunnerEvents {
            subscription: self.bus.subscribe(EVENTS_TOPIC, group).await?,
        })
    }
}

/// The runners' events, read by a durable consumer group.
pub struct RunnerEvents {
    subscription: RawSubscription,
}

/// One partition's events, with the offset to commit once they are handled.
pub struct RunnerEventBatch {
    pub partition_id: u32,
    pub last_offset: u64,
    /// Undecodable messages are left out: no reader of this version can
    /// handle them.
    pub events: Vec<Envelope<RunnerEvent>>,
}

impl RunnerEvents {
    pub async fn poll(&mut self, count: u32) -> Result<Vec<RunnerEventBatch>, BusError> {
        Ok(self
            .subscription
            .poll(count)
            .await?
            .into_iter()
            .filter_map(decode_batch)
            .collect())
    }

    pub async fn commit(&self, batch: &RunnerEventBatch) -> Result<(), BusError> {
        self.subscription
            .commit(batch.partition_id, batch.last_offset)
            .await
    }

    pub async fn close(self) -> Result<(), BusError> {
        self.subscription.close().await
    }
}

fn decode_batch(batch: RawBatch) -> Option<RunnerEventBatch> {
    let last_offset = batch.messages.last()?.offset;
    let events = batch
        .messages
        .iter()
        .filter_map(
            |message| match Envelope::<RunnerEvent>::decode(&message.payload) {
                Ok(event) => Some(event),
                Err(error) => {
                    tracing::warn!(%error, offset = message.offset, "skipping an undecodable runner event");
                    None
                }
            },
        )
        .collect();
    Some(RunnerEventBatch {
        partition_id: batch.partition_id,
        last_offset,
        events,
    })
}

#[cfg(test)]
mod tests {
    use matos_runner_protocol::{RunnerId, TurnAccepted};
    use uuid::Uuid;

    use super::*;
    use crate::raw::RawMessage;

    #[test]
    fn a_batch_keeps_its_last_offset_and_drops_what_it_cannot_read() {
        let event = Envelope::new(RunnerEvent::TurnAccepted(TurnAccepted {
            run_id: Uuid::now_v7(),
            session_id: Uuid::now_v7(),
            runner_id: RunnerId::try_from("poste".to_owned()).unwrap(),
        }));
        let batch = decode_batch(RawBatch {
            partition_id: 2,
            messages: vec![
                RawMessage {
                    offset: 7,
                    payload: event.encode().unwrap(),
                },
                RawMessage {
                    offset: 8,
                    payload: b"{\"version\":9}".to_vec(),
                },
            ],
        })
        .unwrap();

        assert_eq!(batch.partition_id, 2);
        assert_eq!(batch.last_offset, 8);
        assert_eq!(batch.events, vec![event]);
        assert!(
            decode_batch(RawBatch {
                partition_id: 0,
                messages: vec![]
            })
            .is_none()
        );
    }
}
