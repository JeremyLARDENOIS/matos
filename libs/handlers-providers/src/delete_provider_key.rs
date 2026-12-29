use axum::{Extension, extract::State, http::StatusCode};
use matos_core::domain::provider::keys::KeyOwner;
use matos_handlers::{ApiError, Caller};

use crate::{dto::ProviderKeyPath, keys, state::ProvidersState};

#[utoipa::path(
    delete,
    path = "/api/v1/providers/keys/{key_id}",
    operation_id = "deleteProviderKey",
    tag = super::TAG,
    params(("key_id" = matos_common::ProviderKeyId, Path, description = "Key")),
    responses(
        (status = 204, description = "The key is gone"),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is not an organization admin", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such key", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: Send + Sync + 'static>(
    ProviderKeyPath { key_id }: ProviderKeyPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    keys::delete(&state, &caller, KeyOwner::Organization, key_id).await
}
