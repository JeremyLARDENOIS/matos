use matos_common::{CardId, CoreError};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::domain::{
    authorization::Subject,
    card::{CardComment, service::CardService},
    diff_note::{
        DiffNote, DiffNoteId, DiffNoteStatus,
        service::{CreateDiffNote, DiffNoteService, EditDiffNote},
    },
};

impl MatosUseCase {
    #[transactional(diff_note, authz)]
    pub async fn list_diff_notes(
        &self,
        subject: Subject,
        card_id: CardId,
        status: Option<DiffNoteStatus>,
    ) -> Result<Vec<DiffNote>, CoreError> {
        DiffNoteService::new(diff_note_repository, authz)
            .list(subject, card_id, status)
            .await
    }

    #[transactional(diff_note, authz)]
    pub async fn create_diff_note(
        &self,
        subject: Subject,
        card_id: CardId,
        command: CreateDiffNote,
    ) -> Result<DiffNote, CoreError> {
        DiffNoteService::new(diff_note_repository, authz)
            .create(subject, card_id, command)
            .await
    }

    #[transactional(diff_note, authz)]
    pub async fn edit_diff_note(
        &self,
        subject: Subject,
        card_id: CardId,
        id: DiffNoteId,
        command: EditDiffNote,
    ) -> Result<DiffNote, CoreError> {
        DiffNoteService::new(diff_note_repository, authz)
            .edit(subject, card_id, id, command)
            .await
    }

    #[transactional(diff_note, authz)]
    pub async fn delete_diff_note(
        &self,
        subject: Subject,
        card_id: CardId,
        id: DiffNoteId,
    ) -> Result<(), CoreError> {
        DiffNoteService::new(diff_note_repository, authz)
            .delete(subject, card_id, id)
            .await
    }

    /// Posts the caller's drafts on the card as one comment and marks them
    /// sent, in one transaction.
    #[transactional(diff_note, card, card_comment, transcript, emitter, authz)]
    pub async fn send_diff_notes(
        &self,
        subject: Subject,
        card_id: CardId,
    ) -> Result<(CardComment, Vec<DiffNote>), CoreError> {
        let comments = CardService::new(
            card_repository,
            card_comment_repository,
            transcript_repository,
            emitter,
            authz,
        );
        DiffNoteService::new(diff_note_repository, authz)
            .send(subject, card_id, async move |subject, text| {
                comments.comment(subject, card_id, text, None).await
            })
            .await
    }
}
