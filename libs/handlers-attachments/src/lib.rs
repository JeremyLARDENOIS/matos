mod error;
pub mod response;
pub mod upload;

use axum::{
    Extension, Router,
    body::Body,
    extract::{DefaultBodyLimit, State},
    http::{HeaderValue, StatusCode, header},
    response::Response,
};
use axum_extra::routing::{RouterExt, TypedPath};
use matos_core::domain::attachment::AttachmentId;
use matos_handlers::{AppState, Caller};
use serde::Deserialize;

pub use error::AttachmentApiError;
pub use response::AttachmentResponse;

pub const TAG: &str = "attachments";
const MULTIPART_OVERHEAD: u64 = 64 * 1024;

pub fn router(hard_max_bytes: u64) -> Router<AppState> {
    let body_limit =
        usize::try_from(hard_max_bytes.saturating_add(MULTIPART_OVERHEAD)).unwrap_or(usize::MAX);
    Router::new()
        .typed_post(upload::handler)
        .layer(DefaultBodyLimit::max(body_limit))
        .typed_get(content_handler)
        .typed_delete(delete_handler)
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/attachments/{attachment_id}/content")]
pub struct AttachmentContentPath {
    pub attachment_id: AttachmentId,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/attachments/{attachment_id}")]
pub struct AttachmentPath {
    pub attachment_id: AttachmentId,
}

#[utoipa::path(
    get,
    path = "/api/v1/attachments/{attachment_id}/content",
    operation_id = "getAttachmentContent",
    tag = TAG,
    params(("attachment_id" = uuid::Uuid, Path, description = "Attachment identifier")),
    responses(
        (status = 200, description = "The file, with its media type and `Content-Disposition: inline`", content_type = "application/octet-stream"),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the read", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such attachment readable by the caller: a free one is readable by its author only", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn content_handler(
    AttachmentContentPath { attachment_id }: AttachmentContentPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Response, AttachmentApiError> {
    let (attachment, bytes) = state
        .usecase
        .read_attachment(caller.subject(), attachment_id)
        .await?;
    let mut response = Response::new(Body::from(bytes));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(attachment.media_type.as_str()),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_static("inline"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

#[utoipa::path(
    delete,
    path = "/api/v1/attachments/{attachment_id}",
    operation_id = "deleteAttachment",
    tag = TAG,
    params(("attachment_id" = uuid::Uuid, Path, description = "Attachment identifier")),
    responses(
        (status = 204, description = "The free attachment and its bytes are deleted"),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the deletion", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such free attachment uploaded by the caller", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "The attachment already belongs to a message", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn delete_handler(
    AttachmentPath { attachment_id }: AttachmentPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, AttachmentApiError> {
    state
        .usecase
        .delete_attachment(caller.subject(), attachment_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
