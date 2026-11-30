use matos_common::{CardId, CoreError, OrganizationId, RunId};

use super::{Card, CardComment, attributes::CardFilter};
use crate::domain::client::links::Links;

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait CardRepository: Send {
    fn insert(&mut self, card: &Card) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn find(
        &mut self,
        organization_id: OrganizationId,
        id: CardId,
    ) -> impl Future<Output = Result<Option<Card>, CoreError>> + Send;

    /// Like [`Self::find`], without locking the row: for reads.
    fn get(
        &mut self,
        organization_id: OrganizationId,
        id: CardId,
    ) -> impl Future<Output = Result<Option<Card>, CoreError>> + Send;

    /// Saves `card`, whose version was already incremented, only if the stored
    /// version is still `card.version - 1`; `Conflict` otherwise.
    fn update(&mut self, card: &Card) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn link_run_cards(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        span: Option<(u32, u32)>,
        links: &Links,
    ) -> impl Future<Output = Result<Vec<(CardId, i32)>, CoreError>> + Send;

    /// The parents of a card, nearest first.
    fn ancestors(
        &mut self,
        organization_id: OrganizationId,
        id: CardId,
    ) -> impl Future<Output = Result<Vec<CardId>, CoreError>> + Send;

    /// The subtasks of a card that are not done or rejected.
    fn open_subtasks(
        &mut self,
        organization_id: OrganizationId,
        parent: CardId,
    ) -> impl Future<Output = Result<usize, CoreError>> + Send;

    fn list(
        &mut self,
        organization_id: OrganizationId,
        filter: &CardFilter,
    ) -> impl Future<Output = Result<Vec<Card>, CoreError>> + Send;

    fn purge(
        &mut self,
        organization_id: OrganizationId,
        id: CardId,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait CardCommentRepository: Send {
    fn insert(
        &mut self,
        comment: &CardComment,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Oldest first.
    fn list(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> impl Future<Output = Result<Vec<CardComment>, CoreError>> + Send;
}
