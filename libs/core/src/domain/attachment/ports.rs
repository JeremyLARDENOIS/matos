use std::time::Duration;

use bytes::Bytes;
use chrono::{DateTime, Utc};
use matos_common::{CardId, ConversationId, CoreError, OrganizationId};

use super::{Attachment, AttachmentId, Home, reading::AttachmentReading};
use crate::domain::{
    document::ports::DocumentReaderFactory, transcription::ports::TranscriberFactory,
};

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

    fn for_conversation(
        &mut self,
        organization_id: OrganizationId,
        conversation_id: ConversationId,
    ) -> impl Future<Output = Result<Vec<Attachment>, CoreError>> + Send;

    fn claim(
        &mut self,
        organization_id: OrganizationId,
        author: &str,
        ids: &[AttachmentId],
        home: Home,
    ) -> impl Future<Output = Result<Vec<Attachment>, CoreError>> + Send;

    fn delete_free(
        &mut self,
        organization_id: OrganizationId,
        id: AttachmentId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    fn reading(
        &mut self,
        organization_id: OrganizationId,
        id: AttachmentId,
    ) -> impl Future<Output = Result<Option<AttachmentReading>, CoreError>> + Send;

    fn keep_reading(
        &mut self,
        id: AttachmentId,
        reading: &AttachmentReading,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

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

pub trait FileReaders: Send + Sync {
    type Documents: DocumentReaderFactory;
    type Recordings: TranscriberFactory;

    fn documents(&self) -> &Self::Documents;

    fn recordings(&self) -> &Self::Recordings;
}

impl<D: DocumentReaderFactory, T: TranscriberFactory> FileReaders for (D, T) {
    type Documents = D;
    type Recordings = T;

    fn documents(&self) -> &D {
        &self.0
    }

    fn recordings(&self) -> &T {
        &self.1
    }
}
