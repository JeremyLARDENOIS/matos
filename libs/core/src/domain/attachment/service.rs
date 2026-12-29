use bytes::Bytes;
use matos_common::{CardId, ConversationMessageId, CoreError, OrganizationId};

use super::{
    Attachment, AttachmentId, Home, MAX_PER_MESSAGE, checked_limit, effective_limit,
    ports::{AttachmentRepository, AttachmentStore},
};
use crate::domain::{
    authorization::{AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require},
    organization::ports::OrganizationRepository,
};

pub struct AttachmentService<'a, R, S, A> {
    attachments: R,
    store: &'a S,
    authorizer: &'a A,
}

impl<'a, R: AttachmentRepository, S: AttachmentStore, A: Authorizer>
    AttachmentService<'a, R, S, A>
{
    pub fn new(attachments: R, store: &'a S, authorizer: &'a A) -> Self {
        Self {
            attachments,
            store,
            authorizer,
        }
    }

    pub async fn create(
        mut self,
        subject: Subject,
        attachment: Attachment,
        bytes: Bytes,
    ) -> Result<Attachment, CoreError> {
        self.require(subject, Action::AttachmentCreate, None)
            .await?;
        self.attachments.insert(&attachment).await?;
        self.store
            .put(
                &attachment.storage_key,
                attachment.media_type.as_str(),
                bytes,
            )
            .await?;
        Ok(attachment)
    }

    pub async fn read(
        mut self,
        subject: Subject,
        id: AttachmentId,
    ) -> Result<(Attachment, Bytes), CoreError> {
        let attachment = self.visible(&subject, id).await?;
        self.require(subject.clone(), Action::AttachmentRead, Some(id))
            .await?;
        if let Some(card_id) = attachment.card_id {
            require(
                self.authorizer,
                AccessRequest::new(
                    subject,
                    Action::CardRead,
                    ResourceKind::Card,
                    Some(card_id.0),
                ),
            )
            .await?;
        }
        let bytes = self.store.get(&attachment.storage_key).await?;
        Ok((attachment, bytes))
    }

    pub async fn delete(mut self, subject: Subject, id: AttachmentId) -> Result<(), CoreError> {
        let attachment = self.visible(&subject, id).await?;
        self.require(subject.clone(), Action::AttachmentDelete, Some(id))
            .await?;
        if !attachment.is_free() {
            return Err(CoreError::Conflict(
                "the attachment belongs to a message".into(),
            ));
        }
        if !self
            .attachments
            .delete_free(subject.organization_id, id)
            .await?
        {
            return Err(CoreError::NotFound);
        }
        self.store.delete(&attachment.storage_key).await
    }

    pub async fn drop_free(mut self, attachment: &Attachment) -> Result<bool, CoreError> {
        if !self
            .attachments
            .delete_free(attachment.organization_id, attachment.id)
            .await?
        {
            return Ok(false);
        }
        self.store.delete(&attachment.storage_key).await?;
        Ok(true)
    }

    async fn visible(
        &mut self,
        subject: &Subject,
        id: AttachmentId,
    ) -> Result<Attachment, CoreError> {
        let attachment = self
            .attachments
            .find(subject.organization_id, id)
            .await?
            .ok_or(CoreError::NotFound)?;
        if attachment.card_id.is_none() && attachment.created_by_subject != subject.id {
            return Err(CoreError::NotFound);
        }
        Ok(attachment)
    }

    async fn require(
        &self,
        subject: Subject,
        action: Action,
        id: Option<AttachmentId>,
    ) -> Result<(), CoreError> {
        require(
            self.authorizer,
            AccessRequest::new(subject, action, ResourceKind::Attachment, id.map(|id| id.0)),
        )
        .await
    }
}

pub async fn card_attachments<R: AttachmentRepository, A: Authorizer>(
    attachments: &mut R,
    authorizer: &A,
    subject: Subject,
    card_id: CardId,
) -> Result<Vec<Attachment>, CoreError> {
    let organization_id = subject.organization_id;
    require(
        authorizer,
        AccessRequest::new(
            subject,
            Action::CardRead,
            ResourceKind::Card,
            Some(card_id.0),
        ),
    )
    .await?;
    attachments.for_card(organization_id, card_id).await
}

pub async fn claim<R: AttachmentRepository>(
    attachments: &mut R,
    subject: &Subject,
    ids: &[AttachmentId],
    home: Home,
) -> Result<Vec<Attachment>, CoreError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    if ids.len() > MAX_PER_MESSAGE {
        return Err(CoreError::Invalid(format!(
            "a message carries {MAX_PER_MESSAGE} attachments at most"
        )));
    }
    let mut distinct = ids.to_vec();
    distinct.sort_by_key(|id| id.0);
    distinct.dedup();
    if distinct.len() != ids.len() {
        return Err(CoreError::Invalid("an attachment is listed twice".into()));
    }
    let claimed = attachments
        .claim(subject.organization_id, &subject.id, ids, home)
        .await?;
    if claimed.len() != ids.len() {
        return Err(CoreError::Invalid(
            "each attachment must be free and uploaded by the author".into(),
        ));
    }
    Ok(claimed)
}

pub async fn claim_documents<R: AttachmentRepository>(
    attachments: &mut R,
    subject: &Subject,
    ids: &[AttachmentId],
    message_id: ConversationMessageId,
) -> Result<(), CoreError> {
    let claimed = claim(attachments, subject, ids, Home::Message(message_id)).await?;
    if claimed
        .iter()
        .any(|file| file.media_type.readable().is_none())
    {
        return Err(CoreError::Invalid(
            "a conversation takes PDF, audio and video files only".into(),
        ));
    }
    Ok(())
}

pub struct AttachmentLimitService<'a, O, A> {
    organizations: O,
    authorizer: &'a A,
    hard_max: u64,
}

impl<'a, O: OrganizationRepository, A: Authorizer> AttachmentLimitService<'a, O, A> {
    pub fn new(organizations: O, authorizer: &'a A, hard_max: u64) -> Self {
        Self {
            organizations,
            authorizer,
            hard_max,
        }
    }

    pub async fn upload_limit(mut self, subject: Subject) -> Result<u64, CoreError> {
        let organization_id = subject.organization_id;
        require(
            self.authorizer,
            AccessRequest::new(
                subject,
                Action::AttachmentCreate,
                ResourceKind::Attachment,
                None,
            ),
        )
        .await?;
        let own = self
            .organizations
            .attachment_max_bytes(organization_id)
            .await?;
        Ok(effective_limit(own, self.hard_max))
    }

    pub async fn get(mut self, organization_id: OrganizationId) -> Result<u64, CoreError> {
        self.organizations
            .attachment_max_bytes(organization_id)
            .await
    }

    pub async fn set(mut self, subject: Subject, max_bytes: u64) -> Result<u64, CoreError> {
        if !subject.is_admin || subject.actor.is_some() {
            return Err(CoreError::Forbidden {
                reason: Some("only an administrator sets the attachment limit".into()),
            });
        }
        let max_bytes = checked_limit(max_bytes, self.hard_max)?;
        self.organizations
            .set_attachment_max_bytes(subject.organization_id, max_bytes)
            .await?;
        Ok(max_bytes)
    }
}
