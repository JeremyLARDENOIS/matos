use axum::{Extension, Json, extract::State};
use matos_core::domain::provider::{keys::KeyOwner, ports::ModelCatalog};
use matos_handlers::{ApiError, Caller};

use crate::{
    dto::{TestKeyResponse, TestUserProviderKeyPath},
    keys,
    state::ProvidersState,
};

#[utoipa::path(
    post,
    path = "/api/v1/me/providers/keys/{key_id}/test",
    operation_id = "testMyProviderKey",
    tag = super::TAG,
    params(("key_id" = matos_common::ProviderKeyId, Path, description = "Key")),
    responses(
        (status = 200, description = "The outcome of listing the provider's models with the caller's key", body = TestKeyResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is an agent", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such key", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: ModelCatalog + 'static>(
    TestUserProviderKeyPath { key_id }: TestUserProviderKeyPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<TestKeyResponse>, ApiError> {
    keys::test(&state, &caller, KeyOwner::Member, key_id).await
}
