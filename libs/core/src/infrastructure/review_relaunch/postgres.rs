use chrono::{DateTime, Utc};
use matos_common::{CardId, CoreError, OrganizationId, RunId};
use matos_macros::repository;

use crate::{
    domain::{
        execution::RepositoryRef,
        review_relaunch::{
            CardActivity, OpenedPullRequest, RelaunchAttempts,
            ports::{PullRequestRelaunchRepository, WebhookDeliveryRepository},
            pull_number,
        },
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

#[repository(domain = WebhookDelivery, backend = Postgres)]
pub struct PgWebhookDeliveryRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgWebhookDeliveryRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl WebhookDeliveryRepository for PgWebhookDeliveryRepository<'_> {
    async fn record(
        &mut self,
        delivery_id: &str,
        event: &str,
        now: DateTime<Utc>,
        forget_before: DateTime<Utc>,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "DELETE FROM github_webhook_deliveries WHERE received_at < $1",
            forget_before,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let inserted = sqlx::query!(
            r#"
            INSERT INTO github_webhook_deliveries (delivery_id, event, received_at)
            VALUES ($1, $2, $3)
            ON CONFLICT DO NOTHING
            "#,
            delivery_id,
            event,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .rows_affected();
        Ok(inserted == 1)
    }

    async fn forget(&mut self, delivery_id: &str) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "DELETE FROM github_webhook_deliveries WHERE delivery_id = $1",
            delivery_id,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(())
    }
}

#[repository(domain = PullRequestRelaunch, backend = Postgres)]
pub struct PgPullRequestRelaunchRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgPullRequestRelaunchRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

struct OpenedRow {
    run_id: uuid::Uuid,
    card_id: uuid::Uuid,
    initiated_by: String,
    repository: String,
    url: String,
    branch: Option<String>,
}

fn opened_of(organization_id: OrganizationId, row: OpenedRow) -> Option<OpenedPullRequest> {
    let repository = row.repository.parse::<RepositoryRef>().ok()?;
    let number = pull_number(&row.url)?;
    Some(OpenedPullRequest {
        organization_id,
        card_id: CardId(row.card_id),
        run_id: RunId(row.run_id),
        initiated_by: row.initiated_by,
        repository,
        number,
        url: row.url,
        branch: row.branch,
    })
}

struct AttemptsRow {
    automatic_attempts: i32,
    last_relaunch_at: Option<DateTime<Utc>>,
    handed_back_at: Option<DateTime<Utc>>,
}

impl PullRequestRelaunchRepository for PgPullRequestRelaunchRepository<'_> {
    async fn organizations_of_installation(
        &mut self,
        installation_id: i64,
    ) -> Result<Vec<OrganizationId>, CoreError> {
        let mut tx = self.tx.lock().await;
        let ids = sqlx::query_scalar!(
            "SELECT organization_id FROM github_installations WHERE installation_id = $1",
            installation_id,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(ids.into_iter().map(OrganizationId).collect())
    }

    async fn opened(
        &mut self,
        organization_id: OrganizationId,
        repository: &RepositoryRef,
        number: i64,
    ) -> Result<Option<OpenedPullRequest>, CoreError> {
        let mut tx = self.tx.lock().await;
        let suffix = format!("/pull/{number}");
        let row = sqlx::query_as!(
            OpenedRow,
            r#"
            SELECT r.id AS "run_id!", r.card_id AS "card_id!", r.initiated_by AS "initiated_by!",
                   p.key AS "repository!", p.value AS "url!", s.output->>'branch' AS branch
            FROM run_steps s
            JOIN runs r ON r.id = s.run_id
            CROSS JOIN LATERAL jsonb_each_text(
                CASE WHEN jsonb_typeof(s.output->'pull_requests') = 'object'
                     THEN s.output->'pull_requests' ELSE '{}'::jsonb END
            ) AS p(key, value)
            WHERE s.organization_id = $1 AND s.kind = 'execute' AND r.card_id IS NOT NULL
              AND lower(p.key) = lower($2)
              AND right(p.value, length($3)) = $3
            ORDER BY s.started_at DESC
            LIMIT 1
            "#,
            organization_id.0,
            repository.to_string(),
            suffix,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(row.and_then(|row| opened_of(organization_id, row)))
    }

    async fn opened_for_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<Option<OpenedPullRequest>, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query_as!(
            OpenedRow,
            r#"
            SELECT r.id AS "run_id!", r.card_id AS "card_id!", r.initiated_by AS "initiated_by!",
                   p.key AS "repository!", p.value AS "url!", s.output->>'branch' AS branch
            FROM run_steps s
            JOIN runs r ON r.id = s.run_id
            CROSS JOIN LATERAL jsonb_each_text(
                CASE WHEN jsonb_typeof(s.output->'pull_requests') = 'object'
                     THEN s.output->'pull_requests' ELSE '{}'::jsonb END
            ) AS p(key, value)
            WHERE s.organization_id = $1 AND s.kind = 'execute' AND r.card_id = $2
            ORDER BY s.started_at DESC, (lower(p.key) = lower(r.repository)) DESC
            LIMIT 1
            "#,
            organization_id.0,
            card_id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(row.and_then(|row| opened_of(organization_id, row)))
    }

    async fn lock_attempts(
        &mut self,
        opened: &OpenedPullRequest,
        now: DateTime<Utc>,
    ) -> Result<RelaunchAttempts, CoreError> {
        let mut tx = self.tx.lock().await;
        let repository = opened.repository.to_string().to_lowercase();
        sqlx::query!(
            r#"
            INSERT INTO pull_request_relaunches (
                organization_id, card_id, repository, pull_number, updated_at
            )
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT DO NOTHING
            "#,
            opened.organization_id.0,
            opened.card_id.0,
            repository,
            opened.number,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let row = sqlx::query_as!(
            AttemptsRow,
            r#"
            SELECT automatic_attempts, last_relaunch_at, handed_back_at
            FROM pull_request_relaunches
            WHERE organization_id = $1 AND card_id = $2 AND repository = $3 AND pull_number = $4
            FOR UPDATE
            "#,
            opened.organization_id.0,
            opened.card_id.0,
            repository,
            opened.number,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(RelaunchAttempts {
            organization_id: opened.organization_id,
            card_id: opened.card_id,
            repository,
            number: opened.number,
            automatic: row.automatic_attempts,
            last_relaunch_at: row.last_relaunch_at,
            handed_back_at: row.handed_back_at,
        })
    }

    async fn save_attempts(
        &mut self,
        attempts: &RelaunchAttempts,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE pull_request_relaunches
            SET automatic_attempts = $5, last_relaunch_at = $6, handed_back_at = $7, updated_at = $8
            WHERE organization_id = $1 AND card_id = $2 AND repository = $3 AND pull_number = $4
            "#,
            attempts.organization_id.0,
            attempts.card_id.0,
            attempts.repository,
            attempts.number,
            attempts.automatic,
            attempts.last_relaunch_at,
            attempts.handed_back_at,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(())
    }

    async fn reset_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE pull_request_relaunches
            SET automatic_attempts = 0, handed_back_at = NULL, updated_at = $3
            WHERE organization_id = $1 AND card_id = $2
            "#,
            organization_id.0,
            card_id.0,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(())
    }

    async fn card_activity(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<CardActivity, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query!(
            r#"
            SELECT
                (SELECT max(created_at) FROM runs
                 WHERE organization_id = $1 AND card_id = $2) AS last_run_at,
                (SELECT max(created_at) FROM card_comments
                 WHERE organization_id = $1 AND card_id = $2 AND author_actor IS NULL)
                    AS last_member_comment_at
            "#,
            organization_id.0,
            card_id.0,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(CardActivity {
            last_run_at: row.last_run_at,
            last_member_comment_at: row.last_member_comment_at,
        })
    }
}
