use axum::{Extension, Json, extract::State, http::StatusCode};
use matos_core::domain::provider::keys::KeyOwner;
use matos_handlers::{ApiError, Caller};

use crate::{
    dto::{AddKeyRequest, KeyResponse, ProviderKeysPath},
    keys,
    state::ProvidersState,
};

#[utoipa::path(
    post,
    path = "/api/v1/providers/{kind}/keys",
    operation_id = "addProviderKey",
    tag = super::TAG,
    params(("kind" = crate::dto::ProviderKindDto, Path, description = "Provider")),
    request_body = AddKeyRequest,
    responses(
        (status = 201, description = "The key as stored; the secret is not returned", body = KeyResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is not an organization admin", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "Invalid key, label, priority or base URL", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: Send + Sync + 'static>(
    ProviderKeysPath { kind }: ProviderKeysPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<AddKeyRequest>,
) -> Result<(StatusCode, Json<KeyResponse>), ApiError> {
    keys::add(
        &state,
        &caller,
        KeyOwner::Organization,
        kind.into(),
        request,
    )
    .await
}
