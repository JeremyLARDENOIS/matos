use axum::{
    Extension, Json,
    extract::{Multipart, State, multipart::MultipartError},
    http::StatusCode,
};
use axum_extra::routing::TypedPath;
use bytes::BytesMut;
use matos_core::domain::attachment::Upload;
use matos_handlers::{ApiError, AppState, Caller};
use utoipa::ToSchema;

use crate::{AttachmentApiError, AttachmentResponse, TAG};

const FILE_FIELD: &str = "file";

#[derive(TypedPath)]
#[typed_path("/api/v1/attachments")]
pub struct UploadPath;

#[derive(ToSchema)]
pub struct UploadAttachmentRequest {
    #[schema(format = Binary, value_type = String)]
    pub file: String,
}

#[utoipa::path(
    post,
    path = "/api/v1/attachments",
    operation_id = "uploadAttachment",
    tag = TAG,
    request_body(content = UploadAttachmentRequest, content_type = "multipart/form-data"),
    responses(
        (status = 201, description = "The file is stored, free until a message attaches it", body = AttachmentResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the upload", body = matos_handlers::errors::ApiErrorResponse),
        (status = 413, description = "The file is over the organization's limit (code attachment_too_large)", body = matos_handlers::errors::ApiErrorResponse),
        (status = 415, description = "The content is not a PDF, PNG, JPEG, WebP, audio or video file (code attachment_type_unsupported)", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "The multipart body is not a single part named file", body = matos_handlers::errors::ApiErrorResponse),
        (status = 503, description = "Attachment storage is not configured", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    _: UploadPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    multipart: Multipart,
) -> Result<(StatusCode, Json<AttachmentResponse>), AttachmentApiError> {
    if !state.usecase.attachments_enabled() {
        return Err(ApiError::NotConfigured("attachment storage is not configured".into()).into());
    }
    let subject = caller.subject();
    let limit = state
        .usecase
        .attachment_upload_limit(subject.clone())
        .await?;
    let upload = read_file(multipart, limit).await?;
    let attachment = state.usecase.upload_attachment(subject, upload).await?;
    Ok((StatusCode::CREATED, Json(attachment.into())))
}

async fn read_file(mut multipart: Multipart, limit: u64) -> Result<Upload, AttachmentApiError> {
    let mut upload = None;
    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| upload_error(e, limit))?
    {
        if field.name() != Some(FILE_FIELD) || upload.is_some() {
            return Err(invalid());
        }
        let name = field.file_name().unwrap_or_default().to_owned();
        let mut bytes = BytesMut::new();
        while let Some(chunk) = field.chunk().await.map_err(|e| upload_error(e, limit))? {
            if (bytes.len() + chunk.len()) as u64 > limit {
                return Err(AttachmentApiError::TooLarge { max_bytes: limit });
            }
            bytes.extend_from_slice(&chunk);
        }
        upload = Some(Upload {
            name,
            bytes: bytes.freeze(),
        });
    }
    upload.ok_or_else(invalid)
}

fn invalid() -> AttachmentApiError {
    ApiError::BadRequest("send a single part named file".into()).into()
}

fn upload_error(error: MultipartError, limit: u64) -> AttachmentApiError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        AttachmentApiError::TooLarge { max_bytes: limit }
    } else {
        ApiError::BadRequest("the multipart body is invalid".into()).into()
    }
}
