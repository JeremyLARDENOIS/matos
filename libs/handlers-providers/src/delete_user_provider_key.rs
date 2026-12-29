use axum::{Extension, extract::State, http::StatusCode};
use matos_core::domain::provider::keys::KeyOwner;
use matos_handlers::{ApiError, Caller};

use crate::{dto::UserProviderKeyPath, keys, state::ProvidersState};

#[utoipa::path(
    delete,
    path = "/api/v1/me/providers/keys/{key_id}",
    operation_id = "deleteMyProviderKey",
    tag = super::TAG,
    params(("key_id" = matos_common::ProviderKeyId, Path, description = "Key")),
    responses(
        (status = 204, description = "The key is gone"),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is an agent", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such key", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: Send + Sync + 'static>(
    UserProviderKeyPath { key_id }: UserProviderKeyPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    keys::delete(&state, &caller, KeyOwner::Member, key_id).await
}
