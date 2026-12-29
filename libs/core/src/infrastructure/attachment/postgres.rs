use chrono::{DateTime, Utc};
use matos_common::{
    CardCommentId, CardId, ConversationId, ConversationMessageId, CoreError, OrganizationId,
};
use matos_macros::repository;
use uuid::Uuid;

use crate::{
    domain::{
        attachment::{
            Attachment, AttachmentId, Home, MediaType,
            ports::AttachmentRepository,
            reading::{AttachmentReading, Extent},
        },
        provider::{ModelRef, ProviderKind},
    },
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
    message_id: Option<Uuid>,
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
            message_id: row.message_id.map(ConversationMessageId),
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

fn stored_count(count: usize) -> Result<i32, CoreError> {
    i32::try_from(count).map_err(|_| CoreError::Invalid("the file is too long to be kept".into()))
}

fn stored_extent(pages: Option<i32>, voices: Option<i32>) -> Result<Extent, CoreError> {
    let counted = |count: i32| usize::try_from(count).ok();
    match (pages, voices) {
        (Some(pages), None) => counted(pages).map(Extent::Pages),
        (None, Some(voices)) => counted(voices).map(Extent::Voices),
        _ => None,
    }
    .ok_or_else(|| CoreError::Internal("a stored reading has no valid extent".into()))
}

impl AttachmentRepository for PgAttachmentRepository<'_> {
    async fn insert(&mut self, attachment: &Attachment) -> Result<(), CoreError> {
        let size = i64::try_from(attachment.size_bytes)
            .map_err(|_| CoreError::Invalid("the attachment is too large".into()))?;
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO card_attachments (id, organization_id, card_id, comment_id, message_id, name,
                                          media_type, size_bytes, sha256, storage_key,
                                          created_by_subject, created_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            "#,
            attachment.id.0,
            attachment.organization_id.0,
            attachment.card_id.map(|id| id.0),
            attachment.comment_id.map(|id| id.0),
            attachment.message_id.map(|id| id.0),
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
            SELECT id, organization_id, card_id, comment_id, message_id, name, media_type,
                   size_bytes, sha256, storage_key, created_by_subject, created_at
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
            SELECT id, organization_id, card_id, comment_id, message_id, name, media_type,
                   size_bytes, sha256, storage_key, created_by_subject, created_at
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

    async fn for_conversation(
        &mut self,
        organization_id: OrganizationId,
        conversation_id: ConversationId,
    ) -> Result<Vec<Attachment>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            AttachmentRow,
            r#"
            SELECT a.id, a.organization_id, a.card_id, a.comment_id, a.message_id, a.name,
                   a.media_type, a.size_bytes, a.sha256, a.storage_key, a.created_by_subject,
                   a.created_at
            FROM card_attachments a
            JOIN conversation_messages m ON m.id = a.message_id
            WHERE a.organization_id = $1 AND m.conversation_id = $2
            ORDER BY m.seq, a.created_at, a.id
            "#,
            organization_id.0,
            conversation_id.0,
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
        home: Home,
    ) -> Result<Vec<Attachment>, CoreError> {
        let ids: Vec<Uuid> = ids.iter().map(|id| id.0).collect();
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            AttachmentRow,
            r#"
            UPDATE card_attachments
            SET card_id = $4, comment_id = $5, message_id = $6
            WHERE organization_id = $1 AND created_by_subject = $2 AND id = ANY($3)
              AND card_id IS NULL AND message_id IS NULL
            RETURNING id, organization_id, card_id, comment_id, message_id, name, media_type,
                      size_bytes, sha256, storage_key, created_by_subject, created_at
            "#,
            organization_id.0,
            author,
            &ids,
            home.card_id().map(|id| id.0),
            home.comment_id().map(|id| id.0),
            home.message_id().map(|id| id.0),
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
            r#"
            DELETE FROM card_attachments
            WHERE organization_id = $1 AND id = $2 AND card_id IS NULL AND message_id IS NULL
            "#,
            organization_id.0,
            id.0,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(deleted.rows_affected() == 1)
    }

    async fn reading(
        &mut self,
        organization_id: OrganizationId,
        id: AttachmentId,
    ) -> Result<Option<AttachmentReading>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            SELECT r.text, r.pages, r.voices, r.provider, r.model
            FROM attachment_readings r
            JOIN card_attachments a ON a.id = r.attachment_id
            WHERE a.organization_id = $1 AND a.id = $2
            "#,
            organization_id.0,
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(|row| {
            Ok(AttachmentReading {
                text: row.text,
                extent: stored_extent(row.pages, row.voices)?,
                model: ModelRef {
                    provider: ProviderKind::try_from(row.provider.as_str())?,
                    model: row.model,
                    key: None,
                },
            })
        })
        .transpose()
    }

    async fn keep_reading(
        &mut self,
        id: AttachmentId,
        reading: &AttachmentReading,
    ) -> Result<(), CoreError> {
        let (pages, voices) = match reading.extent {
            Extent::Pages(pages) => (Some(stored_count(pages)?), None),
            Extent::Voices(voices) => (None, Some(stored_count(voices)?)),
        };
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO attachment_readings (attachment_id, text, pages, voices, provider, model)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (attachment_id) DO NOTHING
            "#,
            id.0,
            reading.text.replace('\0', ""),
            pages,
            voices,
            reading.model.provider.as_str(),
            reading.model.model,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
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
            SELECT id, organization_id, card_id, comment_id, message_id, name, media_type,
                   size_bytes, sha256, storage_key, created_by_subject, created_at
            FROM card_attachments
            WHERE card_id IS NULL AND message_id IS NULL AND created_at < $1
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
