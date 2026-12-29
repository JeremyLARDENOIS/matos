use chrono::{DateTime, Utc};
use matos_common::{CardId, CoreError, OrganizationId, RunId};

use super::{DiffNote, DiffNoteId, DiffNoteStatus};

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait DiffNoteRepository: Send {
    fn card_exists(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Whether `run_id` is one of the card's runs.
    fn run_of_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        run_id: RunId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    fn insert(&mut self, note: &DiffNote) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Saves body, lines, status and their timestamps.
    fn update(&mut self, note: &DiffNote) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn delete(
        &mut self,
        organization_id: OrganizationId,
        id: DiffNoteId,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Locks the note for the change that follows.
    fn find(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        id: DiffNoteId,
    ) -> impl Future<Output = Result<Option<DiffNote>, CoreError>> + Send;

    /// Oldest first; drafts only when `viewer` wrote them.
    fn list(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        status: Option<DiffNoteStatus>,
        viewer: &str,
    ) -> impl Future<Output = Result<Vec<DiffNote>, CoreError>> + Send;

    /// The drafts `author` wrote on the card, oldest first, locked.
    fn drafts(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        author: &str,
    ) -> impl Future<Output = Result<Vec<DiffNote>, CoreError>> + Send;

    fn mark_sent(
        &mut self,
        organization_id: OrganizationId,
        ids: &[DiffNoteId],
        at: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}
