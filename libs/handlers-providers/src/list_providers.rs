use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_handlers::{ApiError, Caller};
use serde::Deserialize;

use crate::{
    dto::{ProviderGroupResponse, ProviderListResponse},
    state::ProvidersState,
};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/providers")]
pub struct ProvidersPath;

#[utoipa::path(
    get,
    path = "/api/v1/providers",
    operation_id = "listProviders",
    tag = super::TAG,
    responses(
        (status = 200, description = "The organization's keys by provider, with their routing strategy, without the secrets", body = ProviderListResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is an agent", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: Send + Sync + 'static>(
    _: ProvidersPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<ProviderListResponse>, ApiError> {
    let providers = state.usecase.list_providers(caller.subject()).await?;
    Ok(Json(ProviderListResponse {
        providers: providers
            .into_iter()
            .map(ProviderGroupResponse::from)
            .collect(),
    }))
}
