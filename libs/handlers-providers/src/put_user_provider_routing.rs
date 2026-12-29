use axum::{Extension, Json, extract::State, http::StatusCode};
use matos_core::domain::provider::keys::KeyOwner;
use matos_handlers::{ApiError, Caller};

use crate::{
    dto::{RoutingRequest, UserProviderRoutingPath},
    keys,
    state::ProvidersState,
};

#[utoipa::path(
    put,
    path = "/api/v1/me/providers/{kind}/routing",
    operation_id = "putMyProviderRouting",
    tag = super::TAG,
    params(("kind" = crate::dto::ProviderKindDto, Path, description = "Provider")),
    request_body = RoutingRequest,
    responses(
        (status = 204, description = "The strategy is stored"),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is an agent", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: Send + Sync + 'static>(
    UserProviderRoutingPath { kind }: UserProviderRoutingPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<RoutingRequest>,
) -> Result<StatusCode, ApiError> {
    keys::routing(&state, &caller, KeyOwner::Member, kind.into(), request).await
}
