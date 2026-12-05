//! Bytes on any topic of the stream, for the messages that are not matos's
//! domain events: the runners' protocol has its own envelope and topics.

use std::{str::FromStr, sync::Arc};

use iggy::prelude::*;

use crate::{BusError, IggyArgs, tolerate_existing};

/// A connection to the stream that reads and writes raw payloads on the
/// topics it was opened with.
#[derive(Clone)]
pub struct RawBus {
    client: Arc<IggyClient>,
    stream: Identifier,
    partitions: u32,
}

/// One message read from a topic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMessage {
    pub offset: u64,
    pub payload: Vec<u8>,
}

/// The messages one poll read from one partition, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawBatch {
    pub partition_id: u32,
    pub messages: Vec<RawMessage>,
}

/// A durable consumer group on one topic: what it committed is not read
/// again, what it did not is.
pub struct RawSubscription {
    client: Arc<IggyClient>,
    stream: Identifier,
    topic: Identifier,
    group: Identifier,
    consumer: Consumer,
    partitions: u32,
}

fn identifier(name: &str) -> Result<Identifier, BusError> {
    Identifier::from_str(name).map_err(|error| BusError::Topology(error.to_string()))
}

impl RawBus {
    /// Connects, and creates the stream and `topics` unless they exist.
    pub async fn connect(args: &IggyArgs, topics: &[&str]) -> Result<Self, BusError> {
        let client = IggyClient::builder()
            .with_tcp()
            .with_server_address(args.address.clone())
            .build()
            .map_err(|error| BusError::Connect(error.to_string()))?;
        client
            .connect()
            .await
            .map_err(|error| BusError::Connect(error.to_string()))?;
        client
            .login_user(&args.username, &args.password)
            .await
            .map_err(|error| BusError::Connect(error.to_string()))?;
        let stream = identifier(&args.stream)?;
        tolerate_existing(client.create_stream(&args.stream).await.map(drop))?;
        let partitions = args.partitions.max(1);
        for topic in topics {
            let options = TopicCreateOptions {
                partitions_count: Some(partitions),
                ..Default::default()
            };
            tolerate_existing(
                client
                    .create_topic(&stream, topic, &options)
                    .await
                    .map(drop),
            )?;
        }
        Ok(Self {
            client: Arc::new(client),
            stream,
            partitions,
        })
    }

    /// Publishes one message; messages with the same `key` stay in order.
    /// `id` lets a reader drop a copy of a message it already handled.
    pub async fn publish(
        &self,
        topic: &str,
        key: &[u8],
        id: u128,
        payload: Vec<u8>,
    ) -> Result<(), BusError> {
        let topic = identifier(topic)?;
        let message = IggyMessage::builder()
            .id(id)
            .payload(payload.into())
            .build()
            .map_err(|error| BusError::Publish(error.to_string()))?;
        let partitioning = Partitioning::messages_key(key)
            .map_err(|error| BusError::Publish(error.to_string()))?;
        self.client
            .send_messages(&self.stream, &topic, &partitioning, &mut [message])
            .await
            .map(drop)
            .map_err(|error| BusError::Publish(error.to_string()))
    }

    /// Joins `group` on `topic`. A group created now starts after the
    /// messages already there: what came before was for another reader.
    pub async fn subscribe(&self, topic: &str, group: &str) -> Result<RawSubscription, BusError> {
        let subscribe = |error: IggyError| BusError::Subscribe(error.to_string());
        let topic_id = identifier(topic)?;
        let group_id = identifier(group)?;
        let created = match self
            .client
            .create_consumer_group(&self.stream, &topic_id, group)
            .await
        {
            Ok(_) => true,
            Err(IggyError::ConsumerGroupNameAlreadyExists(..)) => false,
            Err(error) => return Err(subscribe(error)),
        };
        self.client
            .join_consumer_group(&self.stream, &topic_id, &group_id)
            .await
            .map_err(subscribe)?;
        let consumer = Consumer::group(group_id.clone());
        if created {
            let details = self
                .client
                .get_topic(&self.stream, &topic_id)
                .await
                .map_err(subscribe)?
                .ok_or_else(|| BusError::Subscribe(format!("topic {topic} not found")))?;
            for partition in details.partitions.iter().filter(|p| p.messages_count > 0) {
                self.client
                    .store_consumer_offset(
                        &consumer,
                        &self.stream,
                        &topic_id,
                        Some(partition.id),
                        partition.current_offset,
                    )
                    .await
                    .map_err(subscribe)?;
            }
        }
        Ok(RawSubscription {
            client: Arc::clone(&self.client),
            stream: self.stream.clone(),
            topic: topic_id,
            group: group_id,
            consumer,
            partitions: self.partitions,
        })
    }
}

impl RawSubscription {
    /// Reads the next messages of each partition the group gives this
    /// member, without committing them: call [`Self::commit`] once they are
    /// handled, so a crash in between reads them again.
    pub async fn poll(&mut self, count: u32) -> Result<Vec<RawBatch>, BusError> {
        let mut batches = Vec::new();
        for _ in 0..self.partitions {
            let polled = self
                .client
                .poll_messages(
                    &self.stream,
                    &self.topic,
                    None,
                    &self.consumer,
                    &PollingStrategy::next(),
                    count,
                    false,
                )
                .await
                .map_err(|error| BusError::Poll(error.to_string()))?;
            if polled.messages.is_empty() {
                continue;
            }
            batches.push(RawBatch {
                partition_id: polled.partition_id,
                messages: polled
                    .messages
                    .iter()
                    .map(|message| RawMessage {
                        offset: message.header.offset,
                        payload: message.payload.to_vec(),
                    })
                    .collect(),
            });
        }
        Ok(batches)
    }

    /// Marks the partition read up to `offset` included.
    pub async fn commit(&self, partition_id: u32, offset: u64) -> Result<(), BusError> {
        self.client
            .store_consumer_offset(
                &self.consumer,
                &self.stream,
                &self.topic,
                Some(partition_id),
                offset,
            )
            .await
            .map_err(|error| BusError::Poll(error.to_string()))
    }

    pub async fn close(self) -> Result<(), BusError> {
        self.client
            .leave_consumer_group(&self.stream, &self.topic, &self.group)
            .await
            .map_err(|error| BusError::Subscribe(error.to_string()))
    }
}
