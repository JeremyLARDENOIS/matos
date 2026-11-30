use std::time::Duration;

use bytes::Bytes;
use chrono::{DateTime, Utc};
use matos_common::{CardCommentId, CardId, CoreError, OrganizationId};

use super::{Attachment, AttachmentId};

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait AttachmentRepository: Send {
    fn insert(
        &mut self,
        attachment: &Attachment,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn find(
        &mut self,
        organization_id: OrganizationId,
        id: AttachmentId,
    ) -> impl Future<Output = Result<Option<Attachment>, CoreError>> + Send;

    fn for_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> impl Future<Output = Result<Vec<Attachment>, CoreError>> + Send;

    fn claim(
        &mut self,
        organization_id: OrganizationId,
        author: &str,
        ids: &[AttachmentId],
        card_id: CardId,
        comment_id: Option<CardCommentId>,
    ) -> impl Future<Output = Result<Vec<Attachment>, CoreError>> + Send;

    fn delete_free(
        &mut self,
        organization_id: OrganizationId,
        id: AttachmentId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    fn free_before(
        &mut self,
        before: DateTime<Utc>,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<Attachment>, CoreError>> + Send;
}

pub trait AttachmentStore: Send + Sync {
    fn put(
        &self,
        key: &str,
        media_type: &str,
        bytes: Bytes,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn get(&self, key: &str) -> impl Future<Output = Result<Bytes, CoreError>> + Send;

    fn delete(&self, key: &str) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn presign_get(
        &self,
        key: &str,
        ttl: Duration,
    ) -> impl Future<Output = Result<String, CoreError>> + Send;
}
