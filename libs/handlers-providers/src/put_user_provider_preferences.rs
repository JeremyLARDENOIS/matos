use axum::{Extension, Json, extract::State};
use matos_core::domain::{provider::ProviderKind, user_provider::service::PutPreferences};
use matos_handlers::{ApiError, Caller};

use crate::{
    dto::{PreferencesRequest, PreferencesResponse, UserProviderPreferencesPath},
    state::ProvidersState,
};

#[utoipa::path(
    put,
    path = "/api/v1/me/providers/{kind}/preferences",
    operation_id = "putMyProviderPreferences",
    tag = super::TAG,
    params(("kind" = crate::dto::ProviderKindDto, Path, description = "Provider")),
    request_body = PreferencesRequest,
    responses(
        (status = 200, description = "What the caller chose for this provider", body = PreferencesResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is an agent", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "The caller has no key of this provider", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "Invalid default model", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: Send + Sync + 'static>(
    UserProviderPreferencesPath { kind }: UserProviderPreferencesPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<PreferencesRequest>,
) -> Result<Json<PreferencesResponse>, ApiError> {
    let preference = state
        .usecase
        .put_user_provider_preferences(PutPreferences {
            subject: caller.subject(),
            kind: ProviderKind::from(kind),
            default_model: request.default_model,
            is_default: request.is_default,
        })
        .await?;
    Ok(Json(preference.into()))
}
