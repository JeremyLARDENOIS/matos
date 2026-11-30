use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath)]
#[typed_path("/api/v1/organization/attachment-limit")]
pub struct AttachmentLimitPath;

#[derive(Debug, Serialize, ToSchema)]
pub struct AttachmentLimitResponse {
    pub max_bytes: u64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetAttachmentLimitRequest {
    pub max_bytes: u64,
}

#[utoipa::path(
    get,
    path = "/api/v1/organization/attachment-limit",
    operation_id = "getAttachmentLimit",
    tag = super::TAG,
    responses(
        (status = 200, description = "The organization's file size limit", body = AttachmentLimitResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn get_handler(
    _: AttachmentLimitPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<AttachmentLimitResponse>, ApiError> {
    let max_bytes = state
        .usecase
        .attachment_limit(caller.organization.id)
        .await?;
    Ok(Json(AttachmentLimitResponse { max_bytes }))
}

#[utoipa::path(
    put,
    path = "/api/v1/organization/attachment-limit",
    operation_id = "setAttachmentLimit",
    tag = super::TAG,
    request_body = SetAttachmentLimitRequest,
    responses(
        (status = 200, description = "The new limit", body = AttachmentLimitResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is not an administrator", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "Zero, or over the deployment's hard maximum", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn put_handler(
    _: AttachmentLimitPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<SetAttachmentLimitRequest>,
) -> Result<Json<AttachmentLimitResponse>, ApiError> {
    let max_bytes = state
        .usecase
        .set_attachment_limit(caller.subject(), request.max_bytes)
        .await?;
    Ok(Json(AttachmentLimitResponse { max_bytes }))
}
