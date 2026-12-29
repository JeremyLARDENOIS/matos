use matos_common::{CardId, CoreError};

use super::ports::CardRepository;
use crate::domain::{
    attachment::ports::{AttachmentRepository, AttachmentStore},
    authorization::{AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require},
};

pub struct CardDeleteService<'a, C, R, S, A> {
    cards: C,
    attachments: R,
    store: Option<&'a S>,
    authorizer: &'a A,
}

impl<'a, C, R, S, A> CardDeleteService<'a, C, R, S, A>
where
    C: CardRepository,
    R: AttachmentRepository,
    S: AttachmentStore,
    A: Authorizer,
{
    pub fn new(cards: C, attachments: R, store: Option<&'a S>, authorizer: &'a A) -> Self {
        Self {
            cards,
            attachments,
            store,
            authorizer,
        }
    }

    pub async fn delete(mut self, subject: Subject, id: CardId) -> Result<(), CoreError> {
        let organization_id = subject.organization_id;
        self.cards
            .find(organization_id, id)
            .await?
            .ok_or(CoreError::NotFound)?;
        require(
            self.authorizer,
            AccessRequest::new(subject, Action::CardDelete, ResourceKind::Card, Some(id.0)),
        )
        .await?;
        let attachments = self.attachments.for_card(organization_id, id).await?;
        if !attachments.is_empty() {
            let store = self.store.ok_or_else(|| {
                CoreError::Internal("attachment storage is not configured".into())
            })?;
            for attachment in &attachments {
                store.delete(&attachment.storage_key).await?;
            }
        }
        self.cards.purge(organization_id, id).await
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use chrono::Utc;
    use matos_common::OrganizationId;

    use super::*;
    use crate::domain::{
        attachment::{
            Attachment, AttachmentId, MediaType,
            ports::{AttachmentStore, MockAttachmentRepository},
        },
        authorization::{Decision, ports::MockAuthorizer},
        card::{Author, Card, CardTitle, Column, ports::MockCardRepository},
    };

    struct Down;

    impl AttachmentStore for Down {
        async fn put(&self, _: &str, _: &str, _: Bytes) -> Result<(), CoreError> {
            Ok(())
        }
        async fn get(&self, _: &str) -> Result<Bytes, CoreError> {
            Err(CoreError::NotFound)
        }
        async fn delete(&self, _: &str) -> Result<(), CoreError> {
            Err(CoreError::Internal("down".into()))
        }
        async fn presign_get(&self, _: &str, _: std::time::Duration) -> Result<String, CoreError> {
            Ok(String::new())
        }
    }

    fn subject() -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id: OrganizationId::new(),
            actor: None,
            is_admin: false,
        }
    }

    fn card(organization_id: OrganizationId) -> Card {
        Card {
            id: CardId::new(),
            organization_id,
            title: CardTitle::try_from("Task".to_string()).unwrap(),
            description: String::new(),
            column: Column::Todo,
            provenance: None,
            created_by_run: None,
            created_by: Author {
                subject: "user-1".into(),
                actor: None,
            },
            version: 1,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            repository_hint: None,
            links: Default::default(),
            attributes: Default::default(),
        }
    }

    fn allow() -> MockAuthorizer {
        let mut authorizer = MockAuthorizer::new();
        authorizer
            .expect_evaluate()
            .returning(|_| Box::pin(async { Ok(Decision::Allow) }));
        authorizer
    }

    #[tokio::test]
    async fn a_failing_store_keeps_the_card() {
        let subject = subject();
        let mut cards = MockCardRepository::new();
        let card = card(subject.organization_id);
        cards.expect_find().returning(move |_, _| {
            let card = card.clone();
            Box::pin(async move { Ok(Some(card)) })
        });
        cards.expect_purge().never();
        let mut attachments = MockAttachmentRepository::new();
        let organization_id = subject.organization_id;
        attachments.expect_for_card().returning(move |_, _| {
            Box::pin(async move {
                Ok(vec![Attachment {
                    id: AttachmentId::new(),
                    organization_id,
                    card_id: Some(CardId::new()),
                    comment_id: None,
                    message_id: None,
                    name: "a.pdf".into(),
                    media_type: MediaType::Pdf,
                    size_bytes: 1,
                    sha256: String::new(),
                    storage_key: "k".into(),
                    created_by_subject: "user-1".into(),
                    created_at: Utc::now(),
                }])
            })
        });
        let authorizer = allow();

        let error = CardDeleteService::new(cards, attachments, Some(&Down), &authorizer)
            .delete(subject, CardId::new())
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::Internal(_)));
    }
}
