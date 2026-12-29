use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId, ProviderKeyId, RunId};

use super::{
    KeyScope, ModelAssignments, ProviderAccess, ProviderKey, ProviderKind, RoutingStrategy,
};

pub trait ProviderKeyRepository: Send {
    fn list(
        &mut self,
        organization_id: OrganizationId,
        scope: &KeyScope,
        kind: Option<ProviderKind>,
    ) -> impl Future<Output = Result<Vec<ProviderKey>, CoreError>> + Send;

    fn find(
        &mut self,
        organization_id: OrganizationId,
        id: ProviderKeyId,
    ) -> impl Future<Output = Result<Option<ProviderKey>, CoreError>> + Send;

    fn insert(&mut self, key: &ProviderKey) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn update(&mut self, key: &ProviderKey) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn delete(
        &mut self,
        organization_id: OrganizationId,
        id: ProviderKeyId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    fn strategy(
        &mut self,
        organization_id: OrganizationId,
        scope: &KeyScope,
        kind: ProviderKind,
    ) -> impl Future<Output = Result<RoutingStrategy, CoreError>> + Send;

    fn set_strategy(
        &mut self,
        organization_id: OrganizationId,
        scope: &KeyScope,
        kind: ProviderKind,
        strategy: RoutingStrategy,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn cool_down(
        &mut self,
        organization_id: OrganizationId,
        id: ProviderKeyId,
        until: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn mark_used(
        &mut self,
        organization_id: OrganizationId,
        id: ProviderKeyId,
        at: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn record_executor_key(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        key: ProviderKeyId,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}

pub trait ModelAssignmentRepository: Send {
    fn get(
        &mut self,
        organization_id: OrganizationId,
    ) -> impl Future<Output = Result<Option<ModelAssignments>, CoreError>> + Send;

    fn put(
        &mut self,
        organization_id: OrganizationId,
        assignments: &ModelAssignments,
        updated_by: &str,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogModel {
    pub provider: ProviderKind,
    pub id: String,
    pub display_name: String,
    pub chat: bool,
    pub embeddings: bool,
    pub transcription: bool,
    pub ocr: bool,
    pub image_input: bool,
    pub pdf_input: bool,
    pub context_window: Option<u64>,
    pub input_price_per_mtok_micros: Option<u64>,
    pub output_price_per_mtok_micros: Option<u64>,
}

/// What a provider announces. Implemented by the runtime adapter, which knows
/// each provider's API; the core only consumes it.
pub trait ModelCatalog: Send + Sync {
    fn list_models(
        &self,
        access: &ProviderAccess,
    ) -> impl Future<Output = Result<Vec<CatalogModel>, CoreError>> + Send;
}
