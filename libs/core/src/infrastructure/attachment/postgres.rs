use chrono::{DateTime, Utc};
use matos_common::{CardCommentId, CardId, CoreError, OrganizationId};
use matos_macros::repository;
use uuid::Uuid;

use crate::{
    domain::attachment::{Attachment, AttachmentId, MediaType, ports::AttachmentRepository},
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

#[repository(domain = Attachment, backend = Postgres)]
pub struct PgAttachmentRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgAttachmentRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

struct AttachmentRow {
    id: Uuid,
    organization_id: Uuid,
    card_id: Option<Uuid>,
    comment_id: Option<Uuid>,
    name: String,
    media_type: String,
    size_bytes: i64,
    sha256: String,
    storage_key: String,
    created_by_subject: String,
    created_at: DateTime<Utc>,
}

impl TryFrom<AttachmentRow> for Attachment {
    type Error = CoreError;

    fn try_from(row: AttachmentRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: AttachmentId(row.id),
            organization_id: OrganizationId(row.organization_id),
            card_id: row.card_id.map(CardId),
            comment_id: row.comment_id.map(CardCommentId),
            name: row.name,
            media_type: MediaType::try_from(row.media_type.as_str())?,
            size_bytes: u64::try_from(row.size_bytes)
                .map_err(|_| CoreError::Internal("stored attachment size is negative".into()))?,
            sha256: row.sha256,
            storage_key: row.storage_key,
            created_by_subject: row.created_by_subject,
            created_at: row.created_at,
        })
    }
}

impl AttachmentRepository for PgAttachmentRepository<'_> {
    async fn insert(&mut self, attachment: &Attachment) -> Result<(), CoreError> {
        let size = i64::try_from(attachment.size_bytes)
            .map_err(|_| CoreError::Invalid("the attachment is too large".into()))?;
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO card_attachments (id, organization_id, card_id, comment_id, name, media_type,
                                          size_bytes, sha256, storage_key, created_by_subject, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
            attachment.id.0,
            attachment.organization_id.0,
            attachment.card_id.map(|id| id.0),
            attachment.comment_id.map(|id| id.0),
            attachment.name,
            attachment.media_type.as_str(),
            size,
            attachment.sha256,
            attachment.storage_key,
            attachment.created_by_subject,
            attachment.created_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn find(
        &mut self,
        organization_id: OrganizationId,
        id: AttachmentId,
    ) -> Result<Option<Attachment>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            AttachmentRow,
            r#"
            SELECT id, organization_id, card_id, comment_id, name, media_type, size_bytes, sha256,
                   storage_key, created_by_subject, created_at
            FROM card_attachments
            WHERE organization_id = $1 AND id = $2
            "#,
            organization_id.0,
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Attachment::try_from)
        .transpose()
    }

    async fn for_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<Vec<Attachment>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            AttachmentRow,
            r#"
            SELECT id, organization_id, card_id, comment_id, name, media_type, size_bytes, sha256,
                   storage_key, created_by_subject, created_at
            FROM card_attachments
            WHERE organization_id = $1 AND card_id = $2
            ORDER BY created_at, id
            "#,
            organization_id.0,
            card_id.0,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Attachment::try_from)
        .collect()
    }

    async fn claim(
        &mut self,
        organization_id: OrganizationId,
        author: &str,
        ids: &[AttachmentId],
        card_id: CardId,
        comment_id: Option<CardCommentId>,
    ) -> Result<Vec<Attachment>, CoreError> {
        let ids: Vec<Uuid> = ids.iter().map(|id| id.0).collect();
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            AttachmentRow,
            r#"
            UPDATE card_attachments
            SET card_id = $4, comment_id = $5
            WHERE organization_id = $1 AND created_by_subject = $2 AND card_id IS NULL
              AND id = ANY($3)
            RETURNING id, organization_id, card_id, comment_id, name, media_type, size_bytes, sha256,
                      storage_key, created_by_subject, created_at
            "#,
            organization_id.0,
            author,
            &ids,
            card_id.0,
            comment_id.map(|id| id.0),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Attachment::try_from)
        .collect()
    }

    async fn delete_free(
        &mut self,
        organization_id: OrganizationId,
        id: AttachmentId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        let deleted = sqlx::query!(
            "DELETE FROM card_attachments WHERE organization_id = $1 AND id = $2 AND card_id IS NULL",
            organization_id.0,
            id.0,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(deleted.rows_affected() == 1)
    }

    async fn free_before(
        &mut self,
        before: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<Attachment>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            AttachmentRow,
            r#"
            SELECT id, organization_id, card_id, comment_id, name, media_type, size_bytes, sha256,
                   storage_key, created_by_subject, created_at
            FROM card_attachments
            WHERE card_id IS NULL AND created_at < $1
            ORDER BY created_at
            LIMIT $2
            "#,
            before,
            limit,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Attachment::try_from)
        .collect()
    }
}
