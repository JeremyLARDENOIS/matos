use axum::{
    Extension, Json, Router,
    extract::{Query, State},
    routing::get,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::{ApiError, AppState};

pub const TAG: &str = "auth";

#[derive(Debug, Clone)]
pub struct AuthConfig {
    pub client_id: String,
    pub resource: String,
}

pub fn router(config: AuthConfig) -> Router<AppState> {
    Router::new()
        .route("/api/v1/auth/config", get(handler))
        .layer(Extension(config))
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AuthConfigQuery {
    /// Slug of the organization whose issuer alone is returned.
    pub organization: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthConfigResponse {
    /// Issuer URLs of the organizations, distinct and sorted.
    pub issuers: Vec<String>,
    /// The public client the `matos` CLI signs in with.
    pub client_id: String,
    /// The API audience, to send as the RFC 8707 `resource` parameter.
    pub resource: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/config",
    operation_id = "getAuthConfig",
    tag = TAG,
    params(AuthConfigQuery),
    responses(
        (status = 200, description = "How a client signs in: the issuers, the CLI client id and the resource", body = AuthConfigResponse),
        (status = 404, description = "No issuer for this organization", body = crate::errors::ApiErrorResponse),
    )
)]
pub async fn handler(
    State(state): State<AppState>,
    Extension(config): Extension<AuthConfig>,
    Query(query): Query<AuthConfigQuery>,
) -> Result<Json<AuthConfigResponse>, ApiError> {
    let issuers = state
        .usecase
        .auth_issuers(query.organization.as_deref())
        .await?;
    Ok(Json(AuthConfigResponse {
        issuers,
        client_id: config.client_id,
        resource: config.resource,
    }))
}
