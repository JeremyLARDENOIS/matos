use axum::{Extension, Json, extract::State, http::StatusCode};
use matos_core::domain::provider::keys::KeyOwner;
use matos_handlers::{ApiError, Caller};

use crate::{
    dto::{ProviderRoutingPath, RoutingRequest},
    keys,
    state::ProvidersState,
};

#[utoipa::path(
    put,
    path = "/api/v1/providers/{kind}/routing",
    operation_id = "putProviderRouting",
    tag = super::TAG,
    params(("kind" = crate::dto::ProviderKindDto, Path, description = "Provider")),
    request_body = RoutingRequest,
    responses(
        (status = 204, description = "The strategy is stored"),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is not an organization admin", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: Send + Sync + 'static>(
    ProviderRoutingPath { kind }: ProviderRoutingPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<RoutingRequest>,
) -> Result<StatusCode, ApiError> {
    keys::routing(
        &state,
        &caller,
        KeyOwner::Organization,
        kind.into(),
        request,
    )
    .await
}
