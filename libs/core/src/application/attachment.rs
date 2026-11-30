use bytes::Bytes;
use chrono::{Duration, Utc};
use matos_common::{CardId, CoreError};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::{
    domain::{
        attachment::{
            Attachment, AttachmentId, FREE_LIFETIME_HOURS, Upload, UploadError,
            service::{AttachmentLimitService, AttachmentService, card_attachments},
        },
        authorization::Subject,
        card::{delete::CardDeleteService, ports::CardRepository},
    },
    infrastructure::attachment::AttachmentSetup,
};

const SWEEP_BATCH: i64 = 200;

impl MatosUseCase {
    fn attachment_setup(&self) -> Result<&AttachmentSetup, CoreError> {
        self.attachments
            .as_deref()
            .ok_or_else(|| CoreError::Internal("attachment storage is not configured".into()))
    }

    #[transactional(organization, authz)]
    pub async fn attachment_upload_limit(&self, subject: Subject) -> Result<u64, CoreError> {
        let hard_max = self.attachment_setup()?.hard_max_bytes;
        AttachmentLimitService::new(organization_repository, authz, hard_max)
            .upload_limit(subject)
            .await
    }

    pub async fn upload_attachment(
        &self,
        subject: Subject,
        upload: Upload,
    ) -> Result<Attachment, UploadError> {
        if !self.attachments_enabled() {
            return Err(UploadError::NotConfigured);
        }
        let limit = self.attachment_upload_limit(subject.clone()).await?;
        let bytes = upload.bytes.clone();
        let attachment = Attachment::free(
            subject.organization_id,
            &subject.id,
            upload,
            limit,
            Utc::now(),
        )?;
        Ok(self.store_attachment(subject, attachment, bytes).await?)
    }

    #[transactional(attachment, authz)]
    async fn store_attachment(
        &self,
        subject: Subject,
        attachment: Attachment,
        bytes: Bytes,
    ) -> Result<Attachment, CoreError> {
        let setup = self.attachment_setup()?;
        AttachmentService::new(attachment_repository, &setup.storage, authz)
            .create(subject, attachment, bytes)
            .await
    }

    #[transactional(attachment, authz)]
    pub async fn read_attachment(
        &self,
        subject: Subject,
        id: AttachmentId,
    ) -> Result<(Attachment, Bytes), CoreError> {
        let setup = self.attachment_setup()?;
        AttachmentService::new(attachment_repository, &setup.storage, authz)
            .read(subject, id)
            .await
    }

    #[transactional(attachment, authz)]
    pub async fn delete_attachment(
        &self,
        subject: Subject,
        id: AttachmentId,
    ) -> Result<(), CoreError> {
        let setup = self.attachment_setup()?;
        AttachmentService::new(attachment_repository, &setup.storage, authz)
            .delete(subject, id)
            .await
    }

    #[transactional(card, attachment, authz)]
    pub async fn card_attachments(
        &self,
        subject: Subject,
        card_id: CardId,
    ) -> Result<Vec<Attachment>, CoreError> {
        let mut card_repository = card_repository;
        card_repository
            .get(subject.organization_id, card_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        let mut attachment_repository = attachment_repository;
        card_attachments(&mut attachment_repository, authz, subject, card_id).await
    }

    #[transactional(card, attachment, authz)]
    pub async fn delete_card(&self, subject: Subject, id: CardId) -> Result<(), CoreError> {
        let store = self.attachments.as_deref().map(|setup| &setup.storage);
        CardDeleteService::new(card_repository, attachment_repository, store, authz)
            .delete(subject, id)
            .await
    }

    #[transactional(organization)]
    pub async fn attachment_limit(
        &self,
        organization_id: matos_common::OrganizationId,
    ) -> Result<u64, CoreError> {
        let hard_max = self
            .attachments
            .as_deref()
            .map_or(u64::MAX, |setup| setup.hard_max_bytes);
        let own = AttachmentLimitService::new(organization_repository, &self.authz, hard_max)
            .get(organization_id)
            .await?;
        Ok(own)
    }

    #[transactional(organization, authz)]
    pub async fn set_attachment_limit(
        &self,
        subject: Subject,
        max_bytes: u64,
    ) -> Result<u64, CoreError> {
        let hard_max = self
            .attachments
            .as_deref()
            .map_or(u64::MAX, |setup| setup.hard_max_bytes);
        AttachmentLimitService::new(organization_repository, authz, hard_max)
            .set(subject, max_bytes)
            .await
    }

    pub async fn sweep_free_attachments(&self, older_than: Duration) -> Result<usize, CoreError> {
        let before = Utc::now() - older_than;
        let expired = self.expired_attachments(before).await?;
        let mut removed = 0;
        for attachment in &expired {
            match self.drop_free_attachment(attachment).await {
                Ok(true) => removed += 1,
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(attachment = %attachment.id, %error, "free attachment not swept");
                }
            }
        }
        Ok(removed)
    }

    pub fn free_attachment_lifetime() -> Duration {
        Duration::hours(FREE_LIFETIME_HOURS)
    }

    #[transactional(attachment)]
    async fn expired_attachments(
        &self,
        before: chrono::DateTime<Utc>,
    ) -> Result<Vec<Attachment>, CoreError> {
        let mut attachment_repository = attachment_repository;
        crate::domain::attachment::ports::AttachmentRepository::free_before(
            &mut attachment_repository,
            before,
            SWEEP_BATCH,
        )
        .await
    }

    #[transactional(attachment, authz)]
    async fn drop_free_attachment(&self, attachment: &Attachment) -> Result<bool, CoreError> {
        let setup = self.attachment_setup()?;
        AttachmentService::new(attachment_repository, &setup.storage, authz)
            .drop_free(attachment)
            .await
    }
}
