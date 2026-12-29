use axum::{Extension, Json, extract::State};
use matos_core::domain::provider::keys::KeyOwner;
use matos_handlers::{ApiError, Caller};

use crate::{
    dto::{KeyResponse, UpdateKeyRequest, UserProviderKeyPath},
    keys,
    state::ProvidersState,
};

#[utoipa::path(
    patch,
    path = "/api/v1/me/providers/keys/{key_id}",
    operation_id = "updateMyProviderKey",
    tag = super::TAG,
    params(("key_id" = matos_common::ProviderKeyId, Path, description = "Key")),
    request_body = UpdateKeyRequest,
    responses(
        (status = 200, description = "The caller's key after the change; its secret cannot be changed", body = KeyResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is an agent", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such key", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "Invalid label or priority", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: Send + Sync + 'static>(
    UserProviderKeyPath { key_id }: UserProviderKeyPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<UpdateKeyRequest>,
) -> Result<Json<KeyResponse>, ApiError> {
    keys::update(&state, &caller, KeyOwner::Member, key_id, request).await
}
