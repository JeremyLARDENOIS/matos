use axum::{Extension, Json, extract::State};
use matos_core::domain::provider::{keys::KeyOwner, ports::ModelCatalog};
use matos_handlers::{ApiError, Caller};

use crate::{
    dto::{TestKeyResponse, TestProviderKeyPath},
    keys,
    state::ProvidersState,
};

#[utoipa::path(
    post,
    path = "/api/v1/providers/keys/{key_id}/test",
    operation_id = "testProviderKey",
    tag = super::TAG,
    params(("key_id" = matos_common::ProviderKeyId, Path, description = "Key")),
    responses(
        (status = 200, description = "The outcome of listing the provider's models with this key", body = TestKeyResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is not an organization admin", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such key", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: ModelCatalog + 'static>(
    TestProviderKeyPath { key_id }: TestProviderKeyPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<TestKeyResponse>, ApiError> {
    keys::test(&state, &caller, KeyOwner::Organization, key_id).await
}
