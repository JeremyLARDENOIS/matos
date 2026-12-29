use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId};
use matos_events::EventEnvelope;
use matos_macros::repository;
use uuid::Uuid;

use crate::{
    domain::notification::{
        Channel, Delivery, MAX_ATTEMPTS, Message, NotificationSettings,
        ports::{
            ApprovalFacts, CardFacts, DeliveryRepository, LinkedMember, NotificationFeed,
            NotificationSettingsRepository, RunFacts,
        },
        retry_delay,
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

struct SettingsRow {
    organization_id: Uuid,
    member_subject: String,
    email: Option<String>,
    email_enabled: bool,
    slack_user_id: Option<String>,
    slack_enabled: bool,
    notify_approvals: bool,
    notify_questions: bool,
    notify_failed_runs: bool,
    include_content: bool,
    updated_at: DateTime<Utc>,
}

impl From<SettingsRow> for NotificationSettings {
    fn from(row: SettingsRow) -> Self {
        Self {
            organization_id: OrganizationId(row.organization_id),
            member_subject: row.member_subject,
            email: row.email,
            email_enabled: row.email_enabled,
            slack_user_id: row.slack_user_id,
            slack_enabled: row.slack_enabled,
            notify_approvals: row.notify_approvals,
            notify_questions: row.notify_questions,
            notify_failed_runs: row.notify_failed_runs,
            include_content: row.include_content,
            updated_at: Some(row.updated_at),
        }
    }
}

async fn find_settings(
    tx: &SharedTx<'_>,
    organization_id: OrganizationId,
    member: &str,
) -> Result<Option<NotificationSettings>, CoreError> {
    let mut tx = tx.lock().await;
    sqlx::query_as!(
        SettingsRow,
        r#"
        SELECT organization_id, member_subject, email, email_enabled, slack_user_id,
               slack_enabled, notify_approvals, notify_questions, notify_failed_runs,
               include_content, updated_at
        FROM member_notification_settings
        WHERE organization_id = $1 AND member_subject = $2
        "#,
        organization_id.0,
        member,
    )
    .fetch_optional(&mut ***tx)
    .await
    .map(|row| row.map(NotificationSettings::from))
    .map_err(map_sqlx_error)
}

#[repository(domain = NotificationSettings, backend = Postgres)]
pub struct PgNotificationSettingsRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgNotificationSettingsRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl NotificationSettingsRepository for PgNotificationSettingsRepository<'_> {
    async fn find(
        &mut self,
        organization_id: OrganizationId,
        member: &str,
    ) -> Result<Option<NotificationSettings>, CoreError> {
        find_settings(&self.tx, organization_id, member).await
    }

    async fn save(&mut self, settings: &NotificationSettings) -> Result<(), CoreError> {
        let updated_at = settings.updated_at.unwrap_or_else(Utc::now);
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO member_notification_settings (
                organization_id, member_subject, email, email_enabled, slack_user_id,
                slack_enabled, notify_approvals, notify_questions, notify_failed_runs,
                include_content, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            ON CONFLICT (organization_id, member_subject) DO UPDATE SET
                email = EXCLUDED.email,
                email_enabled = EXCLUDED.email_enabled,
                slack_user_id = EXCLUDED.slack_user_id,
                slack_enabled = EXCLUDED.slack_enabled,
                notify_approvals = EXCLUDED.notify_approvals,
                notify_questions = EXCLUDED.notify_questions,
                notify_failed_runs = EXCLUDED.notify_failed_runs,
                include_content = EXCLUDED.include_content,
                updated_at = EXCLUDED.updated_at
            "#,
            settings.organization_id.0,
            settings.member_subject,
            settings.email,
            settings.email_enabled,
            settings.slack_user_id,
            settings.slack_enabled,
            settings.notify_approvals,
            settings.notify_questions,
            settings.notify_failed_runs,
            settings.include_content,
            updated_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn slack_members(&mut self, slack_user_id: &str) -> Result<Vec<LinkedMember>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            SELECT s.organization_id, s.member_subject, m.name AS "name?"
            FROM member_notification_settings s
            LEFT JOIN members m
              ON m.organization_id = s.organization_id AND m.subject = s.member_subject
            WHERE s.slack_enabled AND s.slack_user_id = $1
            ORDER BY s.organization_id
            "#,
            slack_user_id,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(rows
            .into_iter()
            .map(|row| LinkedMember {
                organization_id: OrganizationId(row.organization_id),
                name: row.name.unwrap_or_else(|| row.member_subject.clone()),
                member_subject: row.member_subject,
            })
            .collect())
    }

    async fn approval_organization(
        &mut self,
        approval_id: Uuid,
    ) -> Result<Option<OrganizationId>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            "SELECT organization_id FROM approvals WHERE id = $1",
            approval_id,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map(|found| found.map(OrganizationId))
        .map_err(map_sqlx_error)
    }
}

#[repository(domain = NotificationFeed, backend = Postgres)]
pub struct PgNotificationFeed<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgNotificationFeed<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl NotificationFeed for PgNotificationFeed<'_> {
    async fn lock_cursor(&mut self, name: &str) -> Result<Uuid, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO projection_cursors (name, last_event_id, updated_at)
            VALUES ($1, '00000000-0000-0000-0000-000000000000', now())
            ON CONFLICT (name) DO NOTHING
            "#,
            name,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query_scalar!(
            "SELECT last_event_id FROM projection_cursors WHERE name = $1 FOR UPDATE",
            name,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn events_after(
        &mut self,
        cursor: Uuid,
        settle_secs: i64,
        limit: i64,
    ) -> Result<Vec<EventEnvelope>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            SELECT id, envelope
            FROM outbox_events
            WHERE id > $1 AND created_at <= now() - $2::bigint * interval '1 second'
            ORDER BY id
            LIMIT $3
            "#,
            cursor,
            settle_secs,
            limit,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        rows.into_iter()
            .map(|row| {
                serde_json::from_value::<EventEnvelope>(row.envelope)
                    .map(|mut envelope| {
                        envelope.id = row.id;
                        envelope
                    })
                    .map_err(|error| {
                        CoreError::Internal(format!("decoding outbox event {}: {error}", row.id))
                    })
            })
            .collect()
    }

    async fn advance(&mut self, name: &str, to: Uuid) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE projection_cursors SET last_event_id = $2, updated_at = now() WHERE name = $1",
            name,
            to,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn run(
        &mut self,
        organization_id: OrganizationId,
        run_id: Uuid,
    ) -> Result<Option<RunFacts>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            RunFacts,
            r#"
            SELECT r.initiated_by, r.status, r.card_id, c.title AS "card_title?"
            FROM runs r
            LEFT JOIN cards c ON c.id = r.card_id AND c.organization_id = r.organization_id
            WHERE r.organization_id = $1 AND r.id = $2
            "#,
            organization_id.0,
            run_id,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn card(
        &mut self,
        organization_id: OrganizationId,
        card_id: Uuid,
    ) -> Result<Option<CardFacts>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            CardFacts,
            r#"
            SELECT created_by_subject AS created_by, title
            FROM cards
            WHERE organization_id = $1 AND id = $2
            "#,
            organization_id.0,
            card_id,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn approval(
        &mut self,
        organization_id: OrganizationId,
        approval_id: Uuid,
    ) -> Result<Option<ApprovalFacts>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ApprovalFacts,
            "SELECT title, detail FROM approvals WHERE organization_id = $1 AND id = $2",
            organization_id.0,
            approval_id,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn comment_body(
        &mut self,
        organization_id: OrganizationId,
        comment_id: Uuid,
    ) -> Result<Option<String>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            "SELECT body FROM card_comments WHERE organization_id = $1 AND id = $2",
            organization_id.0,
            comment_id,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn settings(
        &mut self,
        organization_id: OrganizationId,
        member: &str,
    ) -> Result<Option<NotificationSettings>, CoreError> {
        find_settings(&self.tx, organization_id, member).await
    }

    async fn insert_delivery(&mut self, delivery: &Delivery) -> Result<bool, CoreError> {
        let message = serde_json::to_value(&delivery.message)
            .map_err(|error| CoreError::Internal(format!("encoding a notification: {error}")))?;
        let mut tx = self.tx.lock().await;
        let inserted = sqlx::query!(
            r#"
            INSERT INTO notification_deliveries (id, organization_id, event_id, member_subject,
                                                 channel, recipient, message, attempts,
                                                 next_attempt_at, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)
            ON CONFLICT (event_id, member_subject, channel) DO NOTHING
            "#,
            delivery.id,
            delivery.organization_id.0,
            delivery.event_id,
            delivery.member_subject,
            delivery.channel.as_str(),
            delivery.recipient,
            message,
            delivery.attempts,
            delivery.created_at,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(inserted.rows_affected() == 1)
    }
}

#[repository(domain = NotificationDelivery, backend = Postgres)]
pub struct PgDeliveryRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgDeliveryRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl DeliveryRepository for PgDeliveryRepository<'_> {
    async fn claim_due(
        &mut self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<Delivery>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE notification_deliveries
            SET status = 'failed', last_error = COALESCE(last_error, 'interrupted on the last attempt')
            WHERE status = 'pending' AND attempts >= $2 AND next_attempt_at <= $1
            "#,
            now,
            MAX_ATTEMPTS,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let rows = sqlx::query!(
            r#"
            WITH due AS (
                SELECT id FROM notification_deliveries
                WHERE status = 'pending' AND next_attempt_at <= $1 AND attempts < $4
                ORDER BY next_attempt_at
                LIMIT $2
                FOR UPDATE SKIP LOCKED
            )
            UPDATE notification_deliveries d
            SET attempts = d.attempts + 1,
                next_attempt_at = $1 + make_interval(secs => $3::double precision * power(4, d.attempts))
            FROM due
            WHERE d.id = due.id
            RETURNING d.id, d.organization_id, d.event_id, d.member_subject, d.channel,
                      d.recipient, d.message, d.attempts, d.created_at
            "#,
            now,
            limit,
            retry_delay(1).num_seconds() as f64,
            MAX_ATTEMPTS,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        rows.into_iter()
            .map(|row| {
                Ok(Delivery {
                    id: row.id,
                    organization_id: OrganizationId(row.organization_id),
                    event_id: row.event_id,
                    member_subject: row.member_subject,
                    channel: Channel::try_from(row.channel.as_str())?,
                    recipient: row.recipient,
                    message: serde_json::from_value::<Message>(row.message).map_err(|error| {
                        CoreError::Internal(format!("stored notification {}: {error}", row.id))
                    })?,
                    attempts: row.attempts,
                    created_at: row.created_at,
                })
            })
            .collect()
    }

    async fn mark_sent(&mut self, id: Uuid, now: DateTime<Utc>) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE notification_deliveries SET status = 'sent', sent_at = $2, last_error = NULL WHERE id = $1",
            id,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn mark_failed(&mut self, id: Uuid, error: &str, give_up: bool) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE notification_deliveries
            SET last_error = $2, status = CASE WHEN $3 THEN 'failed' ELSE status END
            WHERE id = $1
            "#,
            id,
            error,
            give_up,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }
}
