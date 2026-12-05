//! The runner's side of Iggy: it reads the jobs addressed to it and publishes
//! what its turns do. Built on the `iggy` client directly, so the runner does
//! not depend on matos's core.

use std::{str::FromStr, sync::Arc};

use clap::Args;
use iggy::prelude::*;
use matos_runner_protocol::{EVENTS_TOPIC, Envelope, JOBS_TOPIC, Job, RunnerEvent, RunnerId};

#[derive(Clone, Args)]
pub struct BusArgs {
    #[arg(
        long = "iggy-address",
        env = "IGGY_ADDRESS",
        default_value = "localhost:4190"
    )]
    pub address: String,
    #[arg(long = "iggy-username", env = "IGGY_USERNAME", default_value = "iggy")]
    pub username: String,
    #[arg(
        long = "iggy-password",
        env = "IGGY_PASSWORD",
        default_value = "iggy",
        hide_env_values = true
    )]
    pub password: String,
    #[arg(long = "iggy-stream", env = "IGGY_STREAM", default_value = "matos")]
    pub stream: String,
    #[arg(long = "iggy-partitions", env = "IGGY_PARTITIONS", default_value_t = 3)]
    pub partitions: u32,
}

impl std::fmt::Debug for BusArgs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BusArgs")
            .field("address", &self.address)
            .field("username", &self.username)
            .field("password", &"***")
            .field("stream", &self.stream)
            .finish()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum BusError {
    #[error("connecting to iggy: {0}")]
    Connect(String),
    #[error("setting up the runner topics: {0}")]
    Topology(String),
    #[error("publishing to iggy: {0}")]
    Publish(String),
    #[error("polling iggy: {0}")]
    Poll(String),
}

#[derive(Clone)]
pub struct Bus {
    client: Arc<IggyClient>,
    stream: Identifier,
    jobs: Identifier,
    events: Identifier,
    partitions: u32,
    /// The runner's own consumer group: it receives every job, and keeps
    /// those addressed to it.
    group: Identifier,
}

impl Bus {
    pub async fn connect(args: &BusArgs, runner: &RunnerId) -> Result<Self, BusError> {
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
        for topic in [JOBS_TOPIC, EVENTS_TOPIC] {
            let options = TopicCreateOptions {
                partitions_count: Some(args.partitions.max(1)),
                ..Default::default()
            };
            tolerate_existing(
                client
                    .create_topic(&stream, topic, &options)
                    .await
                    .map(drop),
            )?;
        }

        let jobs = identifier(JOBS_TOPIC)?;
        let group_name = format!("runner-{runner}");
        let group = identifier(&group_name)?;
        tolerate_existing(
            client
                .create_consumer_group(&stream, &jobs, &group_name)
                .await
                .map(drop),
        )?;
        client
            .join_consumer_group(&stream, &jobs, &group)
            .await
            .map_err(|error| BusError::Topology(error.to_string()))?;

        Ok(Self {
            client: Arc::new(client),
            stream,
            jobs,
            events: identifier(EVENTS_TOPIC)?,
            partitions: args.partitions.max(1),
            group,
        })
    }

    pub async fn publish(&self, event: RunnerEvent, runner: &RunnerId) -> Result<(), BusError> {
        let key = match event.session_id() {
            Some(session) => session.as_bytes().to_vec(),
            None => runner.as_str().as_bytes().to_vec(),
        };
        let envelope = Envelope::new(event);
        let payload = envelope
            .encode()
            .map_err(|error| BusError::Publish(error.to_string()))?;
        let message = IggyMessage::builder()
            .id(envelope.message_id.as_u128())
            .payload(payload.into())
            .build()
            .map_err(|error| BusError::Publish(error.to_string()))?;
        let partitioning = Partitioning::messages_key(&key)
            .map_err(|error| BusError::Publish(error.to_string()))?;
        self.client
            .send_messages(&self.stream, &self.events, &partitioning, &mut [message])
            .await
            .map(drop)
            .map_err(|error| BusError::Publish(error.to_string()))
    }

    /// The next jobs, committed as they are read: a job is executed at most
    /// once, even if the runner stops halfway. matos fails a turn whose
    /// runner goes silent, rather than have an agent run it twice.
    /// Undecodable messages are logged and dropped.
    pub async fn poll_jobs(&self, count: u32) -> Result<Vec<Envelope<Job>>, BusError> {
        let consumer = Consumer::group(self.group.clone());
        let mut jobs = Vec::new();
        for _ in 0..self.partitions {
            let polled = self
                .client
                .poll_messages(
                    &self.stream,
                    &self.jobs,
                    None,
                    &consumer,
                    &PollingStrategy::next(),
                    count,
                    true,
                )
                .await
                .map_err(|error| BusError::Poll(error.to_string()))?;
            for message in &polled.messages {
                match Envelope::<Job>::decode(&message.payload) {
                    Ok(job) => jobs.push(job),
                    Err(error) => tracing::warn!(%error, "dropping an undecodable job"),
                }
            }
        }
        Ok(jobs)
    }
}

fn identifier(name: &str) -> Result<Identifier, BusError> {
    Identifier::from_str(name).map_err(|error| BusError::Topology(error.to_string()))
}

fn tolerate_existing(result: Result<(), IggyError>) -> Result<(), BusError> {
    match result {
        Err(
            IggyError::StreamNameAlreadyExists(_)
            | IggyError::TopicNameAlreadyExists(..)
            | IggyError::ConsumerGroupNameAlreadyExists(..),
        )
        | Ok(()) => Ok(()),
        Err(error) => Err(BusError::Topology(error.to_string())),
    }
}
