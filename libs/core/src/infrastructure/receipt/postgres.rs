use chrono::{DateTime, Utc};
use matos_common::CoreError;
use matos_macros::repository;

use crate::{
    domain::receipt::{
        Claim, Decision, ExistingReceipt, IdempotencyKey, ReceiptScope, RequestFingerprint,
        StoredResponse, decide, ports::ReceiptRepository,
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

#[repository(domain = Receipt, backend = Postgres)]
pub struct PgReceiptRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgReceiptRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

struct ReceiptRow {
    fingerprint: Vec<u8>,
    status: Option<i16>,
    content_type: Option<String>,
    body: Option<Vec<u8>>,
    created_at: DateTime<Utc>,
}

impl TryFrom<ReceiptRow> for ExistingReceipt {
    type Error = CoreError;

    fn try_from(row: ReceiptRow) -> Result<Self, Self::Error> {
        let bytes: [u8; 32] = row
            .fingerprint
            .try_into()
            .map_err(|_| CoreError::Internal("a stored fingerprint is not 32 bytes".to_owned()))?;
        let response = match row.status {
            Some(status) => Some(StoredResponse {
                status: u16::try_from(status).map_err(|_| {
                    CoreError::Internal("a stored status is out of range".to_owned())
                })?,
                content_type: row.content_type,
                body: row.body.unwrap_or_default(),
            }),
            None => None,
        };
        Ok(Self {
            fingerprint: RequestFingerprint::from_bytes(bytes),
            response,
            created_at: row.created_at,
        })
    }
}

impl ReceiptRepository for PgReceiptRepository<'_> {
    async fn claim(
        &mut self,
        scope: &ReceiptScope,
        key: &IdempotencyKey,
        fingerprint: &RequestFingerprint,
        now: DateTime<Utc>,
    ) -> Result<Claim, CoreError> {
        let mut tx = self.tx.lock().await;
        let inserted = sqlx::query!(
            r#"
            INSERT INTO command_receipts (
                organization_id, subject, idempotency_key, fingerprint, created_at
            )
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT DO NOTHING
            "#,
            scope.organization_id.0,
            scope.subject,
            key.as_str(),
            fingerprint.as_bytes().as_slice(),
            now,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .rows_affected();
        if inserted == 1 {
            return Ok(Claim::Started);
        }
        let row = sqlx::query_as!(
            ReceiptRow,
            r#"
            SELECT fingerprint, status, content_type, body, created_at
            FROM command_receipts
            WHERE organization_id = $1 AND subject = $2 AND idempotency_key = $3
            FOR UPDATE
            "#,
            scope.organization_id.0,
            scope.subject,
            key.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        match decide(
            row.map(ExistingReceipt::try_from).transpose()?,
            fingerprint,
            now,
        ) {
            Decision::Start => Ok(Claim::Started),
            Decision::Restart => {
                sqlx::query!(
                    r#"
                    UPDATE command_receipts
                    SET fingerprint = $4, created_at = $5, status = NULL, content_type = NULL,
                        body = NULL, completed_at = NULL
                    WHERE organization_id = $1 AND subject = $2 AND idempotency_key = $3
                    "#,
                    scope.organization_id.0,
                    scope.subject,
                    key.as_str(),
                    fingerprint.as_bytes().as_slice(),
                    now,
                )
                .execute(&mut ***tx)
                .await
                .map_err(map_sqlx_error)?;
                Ok(Claim::Started)
            }
            Decision::Replay(response) => Ok(Claim::Replay(response)),
            Decision::InProgress => Ok(Claim::InProgress),
            Decision::Reused => Ok(Claim::Reused),
        }
    }

    async fn complete(
        &mut self,
        scope: &ReceiptScope,
        key: &IdempotencyKey,
        response: &StoredResponse,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE command_receipts
            SET status = $4, content_type = $5, body = $6, completed_at = $7
            WHERE organization_id = $1 AND subject = $2 AND idempotency_key = $3
            "#,
            scope.organization_id.0,
            scope.subject,
            key.as_str(),
            i16::try_from(response.status)
                .map_err(|_| CoreError::Invalid("a status is out of range".to_owned()))?,
            response.content_type,
            response.body,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn release(
        &mut self,
        scope: &ReceiptScope,
        key: &IdempotencyKey,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            DELETE FROM command_receipts
            WHERE organization_id = $1 AND subject = $2 AND idempotency_key = $3
              AND status IS NULL
            "#,
            scope.organization_id.0,
            scope.subject,
            key.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn purge(&mut self, before: DateTime<Utc>) -> Result<u64, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!("DELETE FROM command_receipts WHERE created_at < $1", before)
            .execute(&mut ***tx)
            .await
            .map(|done| done.rows_affected())
            .map_err(map_sqlx_error)
    }
}
