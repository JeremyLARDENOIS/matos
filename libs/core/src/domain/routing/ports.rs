use matos_common::{CardId, CoreError, OrganizationId};

use super::{CardRouting, RouterAnswer, RoutingChange, RoutingRequest};
use crate::domain::provider::ModelTarget;

/// The Routeur: a chat model that names the candidate a task suits. It
/// returns what the model said; the caller validates it.
#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait TaskRouter: Send + Sync {
    fn route(
        &self,
        target: &ModelTarget,
        request: &RoutingRequest,
    ) -> impl Future<Output = Result<RouterAnswer, CoreError>> + Send;
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait CardRoutingRepository: Send {
    fn record(
        &mut self,
        routing: &CardRouting,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn get(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> impl Future<Output = Result<Option<CardRouting>, CoreError>> + Send;

    fn record_change(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        change: &RoutingChange,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}
