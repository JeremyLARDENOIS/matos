use bytes::Bytes;
use chrono::{Duration, Utc};
use matos_common::{CardId, CoreError};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::{
    domain::{
        attachment::{
            Attachment, AttachmentId, FREE_LIFETIME_HOURS, MAX_PER_MESSAGE, Upload, UploadError,
            effective_limit,
            ports::{AttachmentRepository, AttachmentStore},
            service::{AttachmentLimitService, AttachmentService, card_attachments},
        },
        authorization::Subject,
        card::{delete::CardDeleteService, ports::CardRepository},
        execution::TaskAttachment,
        integration::intervention::ModelAttachment,
    },
    infrastructure::attachment::AttachmentSetup,
};

const SWEEP_BATCH: i64 = 200;
const CALL_MAX_BYTES: u64 = 24 * 1024 * 1024;

fn call_cap(per_file: u64) -> u64 {
    per_file
        .saturating_mul(MAX_PER_MESSAGE as u64)
        .min(CALL_MAX_BYTES)
}

async fn model_attachments<S: AttachmentStore>(
    store: &S,
    files: &[Attachment],
    cap: u64,
) -> Result<Vec<ModelAttachment>, CoreError> {
    let total: u64 = files.iter().map(|file| file.size_bytes).sum();
    if total > cap {
        return Err(CoreError::Invalid(format!(
            "les pièces jointes de la carte pèsent {total} octets, au-delà des {cap} octets qu'un appel accepte : retirez des fichiers de la carte puis relancez l'agent"
        )));
    }
    let mut loaded = Vec::with_capacity(files.len());
    for file in files {
        let bytes = store.get(&file.storage_key).await?;
        loaded.extend(ModelAttachment::new(file.media_type, bytes));
    }
    Ok(loaded)
}

async fn task_attachments<S: AttachmentStore>(
    store: &S,
    files: &[Attachment],
    ttl: std::time::Duration,
) -> Result<Vec<TaskAttachment>, CoreError> {
    let mut links = Vec::with_capacity(files.len());
    for file in files {
        links.push(TaskAttachment {
            name: file.name.clone(),
            media_type: file.media_type.as_str().to_owned(),
            url: store.presign_get(&file.storage_key, ttl).await?,
        });
    }
    Ok(links)
}

impl MatosUseCase {
    pub(super) fn attachment_setup(&self) -> Result<&AttachmentSetup, CoreError> {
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

    #[transactional(attachment)]
    pub(crate) async fn card_files(
        &self,
        organization_id: matos_common::OrganizationId,
        card_id: CardId,
    ) -> Result<Vec<Attachment>, CoreError> {
        let mut attachment_repository = attachment_repository;
        attachment_repository
            .for_card(organization_id, card_id)
            .await
    }

    pub(crate) async fn files_for_model(
        &self,
        organization_id: matos_common::OrganizationId,
        files: &[Attachment],
    ) -> Result<Vec<ModelAttachment>, CoreError> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let setup = self.attachment_setup()?;
        let own = self.attachment_limit(organization_id).await?;
        let cap = call_cap(effective_limit(own, setup.hard_max_bytes));
        model_attachments(&setup.storage, files, cap).await
    }

    pub(crate) async fn files_for_task(
        &self,
        files: &[Attachment],
        ttl: std::time::Duration,
    ) -> Result<Vec<TaskAttachment>, CoreError> {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        task_attachments(&self.attachment_setup()?.storage, files, ttl).await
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use matos_common::OrganizationId;

    use super::*;
    use crate::{
        domain::attachment::{MediaType, ports::AttachmentStore, store_key},
        infrastructure::attachment::MemoryAttachmentStore,
    };

    fn file(name: &str, media_type: MediaType, size_bytes: u64) -> Attachment {
        let organization_id = OrganizationId::new();
        let id = AttachmentId::new();
        Attachment {
            id,
            organization_id,
            card_id: Some(CardId::new()),
            comment_id: None,
            message_id: None,
            name: name.into(),
            media_type,
            size_bytes,
            sha256: String::new(),
            storage_key: store_key(organization_id, id),
            created_by_subject: "ann".into(),
            created_at: Utc::now(),
        }
    }

    async fn stored(store: &MemoryAttachmentStore, file: &Attachment, bytes: &'static [u8]) {
        store
            .put(&file.storage_key, "x", Bytes::from_static(bytes))
            .await
            .unwrap();
    }

    #[test]
    fn a_call_carries_a_message_worth_of_files_and_never_more_than_the_provider_takes() {
        assert_eq!(call_cap(1_000), 5_000);
        assert_eq!(call_cap(100 * 1024 * 1024), CALL_MAX_BYTES);
        assert_eq!(call_cap(u64::MAX), CALL_MAX_BYTES);
    }

    #[tokio::test]
    async fn the_bytes_of_each_file_reach_the_model_in_order() {
        let store = MemoryAttachmentStore::default();
        let png = file("a.png", MediaType::Png, 4);
        let pdf = file("b.pdf", MediaType::Pdf, 5);
        stored(&store, &png, b"\x89PNG").await;
        stored(&store, &pdf, b"%PDF-").await;

        let loaded = model_attachments(&store, &[png, pdf], 100).await.unwrap();

        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].media_type, "image/png");
        assert_eq!(loaded[0].bytes, Bytes::from_static(b"\x89PNG"));
        assert_eq!(loaded[1].media_type, "application/pdf");
    }

    #[tokio::test]
    async fn files_past_the_cap_fail_before_any_byte_is_read() {
        let store = MemoryAttachmentStore::default();
        let big = file("big.pdf", MediaType::Pdf, 60);
        let more = file("more.pdf", MediaType::Pdf, 50);

        let error = model_attachments(&store, &[big, more], 100)
            .await
            .unwrap_err();

        let CoreError::Invalid(message) = error else {
            panic!("invalid expected");
        };
        assert!(message.contains("110"), "{message}");
        assert!(message.contains("100"), "{message}");
    }

    #[tokio::test]
    async fn a_task_link_names_the_file_and_carries_the_presigned_url() {
        let store = MemoryAttachmentStore::default();
        let pdf = file("b.pdf", MediaType::Pdf, 5);

        let links = task_attachments(
            &store,
            std::slice::from_ref(&pdf),
            std::time::Duration::from_secs(900),
        )
        .await
        .unwrap();

        assert_eq!(links.len(), 1);
        assert_eq!(links[0].name, "b.pdf");
        assert_eq!(links[0].media_type, "application/pdf");
        assert_eq!(links[0].url, format!("memory://{}", pdf.storage_key));
    }
}
