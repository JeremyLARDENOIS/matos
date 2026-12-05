#![allow(clippy::unwrap_used)]

//! The runner topics against a live Iggy: skipped without `IGGY_ADDRESS`,
//! required with `REQUIRE_IGGY=1`.

use std::time::Duration;

use iggy::prelude::*;
use matos_bus_iggy::{IggyArgs, raw::RawBus, runner::RunnerJobs};
use matos_runner_protocol::{
    EVENTS_TOPIC, Envelope, JOBS_TOPIC, Job, RunnerEvent, RunnerId, TurnAccepted, TurnCancel,
};
use uuid::Uuid;

fn address() -> Option<String> {
    match std::env::var("IGGY_ADDRESS") {
        Ok(address) => Some(address),
        Err(_) if std::env::var("REQUIRE_IGGY").as_deref() == Ok("1") => {
            panic!("IGGY_ADDRESS is required when REQUIRE_IGGY=1")
        }
        Err(_) => None,
    }
}

fn args(address: String) -> IggyArgs {
    IggyArgs {
        address,
        username: "iggy".into(),
        password: "iggy".into(),
        stream: format!("test-{}", Uuid::now_v7().simple()),
        partitions: 3,
    }
}

async fn drop_stream(args: &IggyArgs) {
    let Ok(client) = IggyClient::builder()
        .with_tcp()
        .with_server_address(args.address.clone())
        .build()
    else {
        return;
    };
    if client.connect().await.is_err()
        || client
            .login_user(&args.username, &args.password)
            .await
            .is_err()
    {
        return;
    }
    if let Ok(stream) = Identifier::from_str_value(&args.stream) {
        let _ = client.delete_stream(&stream).await;
    }
}

fn runner() -> RunnerId {
    RunnerId::try_from("poste".to_owned()).unwrap()
}

#[tokio::test]
async fn events_are_read_again_until_committed_and_jobs_reach_their_topic() {
    let Some(address) = address() else {
        eprintln!("skipped: IGGY_ADDRESS is unset");
        return;
    };
    let args = args(address);
    let jobs = RunnerJobs::connect(&args).await.unwrap();
    let raw = RawBus::connect(&args, &[]).await.unwrap();
    let mut events = jobs.events("api-runner-events").await.unwrap();
    let mut job_reader = raw.subscribe(JOBS_TOPIC, "a-runner").await.unwrap();

    let accepted = Envelope::new(RunnerEvent::TurnAccepted(TurnAccepted {
        run_id: Uuid::now_v7(),
        session_id: Uuid::now_v7(),
        runner_id: runner(),
    }));
    raw.publish(
        EVENTS_TOPIC,
        b"key",
        accepted.message_id.as_u128(),
        accepted.encode().unwrap(),
    )
    .await
    .unwrap();
    let cancel = Job::TurnCancel(TurnCancel {
        run_id: Uuid::now_v7(),
        session_id: Uuid::now_v7(),
        runner_id: runner(),
    });
    jobs.send(cancel.clone()).await.unwrap();

    let mut first = Vec::new();
    for _ in 0..20 {
        first = events.poll(10).await.unwrap();
        if !first.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].events, vec![accepted.clone()]);

    let again = events.poll(10).await.unwrap();
    assert_eq!(again.len(), 1, "not committed: read again");
    events.commit(&again[0]).await.unwrap();
    assert!(events.poll(10).await.unwrap().is_empty());

    let read = job_reader.poll(10).await.unwrap();
    let job = Envelope::<Job>::decode(&read[0].messages[0].payload).unwrap();
    assert_eq!(job.body, cancel);

    drop_stream(&args).await;
}
