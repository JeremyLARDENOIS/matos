#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicUsize, Ordering};

use chrono::{Duration, Utc};
use matos_common::{CoreError, OrganizationId};
use matos_core::{
    MatosUseCase,
    domain::{
        authorization::Subject,
        notification::{Delivery, EnabledChannels, SettingsUpdate, ports::NotificationSender},
    },
    infrastructure::postgres,
};
use matos_events::{EventEnvelope, run::RunFinished};
use sqlx::PgPool;
use uuid::Uuid;

const SLACK_ONLY: EnabledChannels = EnabledChannels {
    email: false,
    slack: true,
};

fn database_url() -> Option<String> {
    match std::env::var("DATABASE_URL") {
        Ok(url) => Some(url),
        Err(_) if std::env::var("REQUIRE_DATABASE_URL").as_deref() == Ok("1") => {
            panic!("DATABASE_URL is required when REQUIRE_DATABASE_URL=1")
        }
        Err(_) => None,
    }
}

struct World {
    pool: PgPool,
    usecase: MatosUseCase,
    organization_id: OrganizationId,
}

async fn world() -> Option<World> {
    let Some(url) = database_url() else {
        eprintln!("skipped: DATABASE_URL is unset");
        return None;
    };
    let pool = postgres::connect(&url, 2).await.unwrap();
    let id = Uuid::now_v7();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
    )
    .bind(id)
    .bind(format!("test-{}", id.simple()))
    .bind(format!("http://idp.test/realms/{id}"))
    .execute(&pool)
    .await
    .unwrap();
    Some(World {
        usecase: MatosUseCase::with_test_policies(pool.clone()),
        pool,
        organization_id: OrganizationId(id),
    })
}

impl World {
    fn member(&self, subject: &str) -> Subject {
        Subject {
            id: subject.into(),
            organization_id: self.organization_id,
            actor: None,
            is_admin: false,
        }
    }

    async fn link_slack(&self, subject: &str) {
        self.usecase
            .update_notification_settings(
                self.member(subject),
                SettingsUpdate {
                    email: Some(format!("{subject}@acme.test")),
                    email_enabled: true,
                    slack_user_id: Some("U0123ABCD".into()),
                    slack_enabled: true,
                    notify_approvals: true,
                    notify_questions: true,
                    notify_failed_runs: true,
                    include_content: false,
                },
            )
            .await
            .unwrap();
    }

    async fn failed_run(&self, initiator: &str) -> Uuid {
        let card_id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO cards (id, organization_id, title, description, \"column\", created_by_subject, version, created_at, updated_at) \
             VALUES ($1, $2, 'Revue sécurité', '', 'todo', $3, 1, now(), now())",
        )
        .bind(card_id)
        .bind(self.organization_id.0)
        .bind(initiator)
        .execute(&self.pool)
        .await
        .unwrap();
        let run_id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO runs (id, organization_id, card_id, initiated_by, status, pipeline, failure, created_at) \
             VALUES ($1, $2, $3, $4, 'failed', '{agent_task}', 'délai dépassé', now())",
        )
        .bind(run_id)
        .bind(self.organization_id.0)
        .bind(card_id)
        .bind(initiator)
        .execute(&self.pool)
        .await
        .unwrap();
        run_id
    }

    async fn emit_failure(&self, run_id: Uuid) -> Uuid {
        let envelope = EventEnvelope::wrap(
            &RunFinished {
                run_id,
                organization_id: self.organization_id.0,
                status: "failed".into(),
                failure: Some("délai dépassé".into()),
            },
            Utc::now(),
            None,
        )
        .unwrap();
        sqlx::query(
            "INSERT INTO outbox_events (id, organization_id, topic, kind, partition_key, envelope, created_at) \
             VALUES ($1, $2, 'runs', $3, $4, $5, now() - interval '1 minute')",
        )
        .bind(envelope.id)
        .bind(self.organization_id.0)
        .bind(&envelope.kind)
        .bind(envelope.partition_key)
        .bind(serde_json::to_value(&envelope).unwrap())
        .execute(&self.pool)
        .await
        .unwrap();
        envelope.id
    }

    async fn plan_everything(&self) {
        while self
            .usecase
            .plan_notifications(SLACK_ONLY, 500, 0)
            .await
            .unwrap()
            == 500
        {}
    }

    async fn deliveries(
        &self,
        event_id: Uuid,
    ) -> Vec<(String, String, String, i16, Option<String>)> {
        sqlx::query_as(
            "SELECT channel, recipient, status, attempts, message->>'summary' FROM notification_deliveries WHERE event_id = $1",
        )
        .bind(event_id)
        .fetch_all(&self.pool)
        .await
        .unwrap()
    }

    async fn rewind_to(&self, cursor: Uuid) {
        sqlx::query(
            "UPDATE projection_cursors SET last_event_id = $1 WHERE name = 'notifications'",
        )
        .bind(cursor)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn make_due(&self, event_id: Uuid) {
        sqlx::query(
            "UPDATE notification_deliveries SET next_attempt_at = now() - interval '1 second' WHERE event_id = $1",
        )
        .bind(event_id)
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn a_member_reads_the_defaults_then_their_saved_settings() {
    let Some(world) = world().await else {
        return;
    };
    let defaults = world
        .usecase
        .notification_settings(world.member("claire"))
        .await
        .unwrap();
    assert!(defaults.notify_approvals && !defaults.include_content);
    assert_eq!(defaults.updated_at, None);

    world.link_slack("claire").await;
    let saved = world
        .usecase
        .notification_settings(world.member("claire"))
        .await
        .unwrap();
    assert_eq!(saved.slack_user_id.as_deref(), Some("U0123ABCD"));
    assert!(saved.email_enabled && saved.slack_enabled);
    assert!(saved.updated_at.is_some());

    world
        .usecase
        .update_notification_settings(
            world.member("claire"),
            SettingsUpdate {
                email: None,
                email_enabled: false,
                slack_user_id: None,
                slack_enabled: false,
                notify_approvals: false,
                notify_questions: true,
                notify_failed_runs: true,
                include_content: true,
            },
        )
        .await
        .unwrap();
    let replaced = world
        .usecase
        .notification_settings(world.member("claire"))
        .await
        .unwrap();
    assert_eq!(replaced.email, None);
    assert!(!replaced.notify_approvals && replaced.include_content);
    let rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM member_notification_settings WHERE organization_id = $1",
    )
    .bind(world.organization_id.0)
    .fetch_one(&world.pool)
    .await
    .unwrap();
    assert_eq!(rows, 1);
}

#[tokio::test]
async fn an_agent_cannot_read_settings() {
    let Some(world) = world().await else {
        return;
    };
    let agent = Subject {
        actor: Some("matos-agent-writer".into()),
        ..world.member("claire")
    };
    assert!(matches!(
        world.usecase.notification_settings(agent).await,
        Err(CoreError::Forbidden { .. })
    ));
}

#[tokio::test]
async fn a_failed_run_is_planned_once_per_member_and_channel() {
    let Some(world) = world().await else {
        return;
    };
    world.plan_everything().await;
    world.link_slack("claire").await;
    let before = Uuid::now_v7();
    let run_id = world.failed_run("claire").await;
    let event_id = world.emit_failure(run_id).await;

    world.plan_everything().await;
    let planned = world.deliveries(event_id).await;
    assert_eq!(
        planned,
        [(
            "slack".to_owned(),
            "U0123ABCD".to_owned(),
            "pending".to_owned(),
            0,
            None
        )]
    );

    world.rewind_to(before).await;
    world.plan_everything().await;
    assert_eq!(world.deliveries(event_id).await.len(), 1);
}

struct FlakySender {
    failures_left: AtomicUsize,
    sent: AtomicUsize,
}

impl NotificationSender for FlakySender {
    fn channels(&self) -> EnabledChannels {
        SLACK_ONLY
    }

    async fn send(&self, _delivery: &Delivery) -> Result<(), CoreError> {
        if self
            .failures_left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |left| {
                left.checked_sub(1)
            })
            .is_ok()
        {
            return Err(CoreError::Internal("slack down".into()));
        }
        self.sent.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[tokio::test]
async fn a_delivery_is_retried_with_backoff_then_given_up_after_three_attempts() {
    let Some(world) = world().await else {
        return;
    };
    world.plan_everything().await;
    world.link_slack("malik").await;
    let run_id = world.failed_run("malik").await;
    let event_id = world.emit_failure(run_id).await;
    world.plan_everything().await;
    let failing = FlakySender {
        failures_left: AtomicUsize::new(usize::MAX),
        sent: AtomicUsize::new(0),
    };

    world
        .usecase
        .deliver_notifications(&failing, 500)
        .await
        .unwrap();
    let (_, _, status, attempts, _) = world.deliveries(event_id).await.remove(0);
    assert_eq!((status.as_str(), attempts), ("pending", 1));
    let next: chrono::DateTime<Utc> = sqlx::query_scalar(
        "SELECT next_attempt_at FROM notification_deliveries WHERE event_id = $1",
    )
    .bind(event_id)
    .fetch_one(&world.pool)
    .await
    .unwrap();
    assert!(next > Utc::now() + Duration::seconds(20));

    world
        .usecase
        .deliver_notifications(&failing, 500)
        .await
        .unwrap();
    assert_eq!(world.deliveries(event_id).await[0].3, 1);

    world.make_due(event_id).await;
    world
        .usecase
        .deliver_notifications(&failing, 500)
        .await
        .unwrap();
    world.make_due(event_id).await;
    world
        .usecase
        .deliver_notifications(&failing, 500)
        .await
        .unwrap();
    let (_, _, status, attempts, _) = world.deliveries(event_id).await.remove(0);
    assert_eq!((status.as_str(), attempts), ("failed", 3));
    let error: Option<String> =
        sqlx::query_scalar("SELECT last_error FROM notification_deliveries WHERE event_id = $1")
            .bind(event_id)
            .fetch_one(&world.pool)
            .await
            .unwrap();
    assert!(error.unwrap().contains("slack down"));

    world.make_due(event_id).await;
    world
        .usecase
        .deliver_notifications(&failing, 500)
        .await
        .unwrap();
    assert_eq!(world.deliveries(event_id).await[0].3, 3);
}

#[tokio::test]
async fn a_delivered_notification_is_marked_sent() {
    let Some(world) = world().await else {
        return;
    };
    world.plan_everything().await;
    world.link_slack("nora").await;
    let run_id = world.failed_run("nora").await;
    let event_id = world.emit_failure(run_id).await;
    world.plan_everything().await;
    let sender = FlakySender {
        failures_left: AtomicUsize::new(0),
        sent: AtomicUsize::new(0),
    };
    world.make_due(event_id).await;
    world
        .usecase
        .deliver_notifications(&sender, 500)
        .await
        .unwrap();
    let (_, _, status, attempts, _) = world.deliveries(event_id).await.remove(0);
    assert_eq!((status.as_str(), attempts), ("sent", 1));
    assert!(sender.sent.load(Ordering::SeqCst) >= 1);
}
