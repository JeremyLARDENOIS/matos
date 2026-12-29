use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_handlers::{ApiError, Caller};
use serde::Deserialize;

use crate::{
    dto::{UserProviderGroupResponse, UserProviderListResponse},
    state::ProvidersState,
};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/me/providers")]
pub struct UserProvidersPath;

#[utoipa::path(
    get,
    path = "/api/v1/me/providers",
    operation_id = "listMyProviders",
    tag = super::TAG,
    responses(
        (status = 200, description = "The caller's own keys by provider, with their routing strategy and preferences, without the secrets", body = UserProviderListResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is an agent", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: Send + Sync + 'static>(
    _: UserProvidersPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<UserProviderListResponse>, ApiError> {
    let providers = state.usecase.list_user_providers(caller.subject()).await?;
    Ok(Json(UserProviderListResponse {
        providers: providers
            .into_iter()
            .map(UserProviderGroupResponse::from)
            .collect(),
    }))
}
