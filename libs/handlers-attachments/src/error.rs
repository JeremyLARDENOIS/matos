use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use matos_common::CoreError;
use matos_core::domain::attachment::UploadError;
use matos_handlers::{ApiError, errors::ApiErrorResponse};

#[derive(Debug)]
pub enum AttachmentApiError {
    TooLarge { max_bytes: u64 },
    Unsupported,
    Api(ApiError),
}

impl From<ApiError> for AttachmentApiError {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl From<CoreError> for AttachmentApiError {
    fn from(error: CoreError) -> Self {
        Self::Api(error.into())
    }
}

impl From<UploadError> for AttachmentApiError {
    fn from(error: UploadError) -> Self {
        match error {
            UploadError::TooLarge { max_bytes } => Self::TooLarge { max_bytes },
            UploadError::UnsupportedType => Self::Unsupported,
            UploadError::NotConfigured => Self::Api(ApiError::NotConfigured(
                "attachment storage is not configured: set S3_ENDPOINT, S3_BUCKET, S3_ACCESS_KEY and S3_SECRET_KEY".into(),
            )),
            UploadError::Core(error) => error.into(),
        }
    }
}

impl IntoResponse for AttachmentApiError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::Api(error) => return error.into_response(),
            Self::TooLarge { max_bytes } => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "attachment_too_large",
                format!("the file is over the limit of {max_bytes} bytes"),
            ),
            Self::Unsupported => (
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "attachment_type_unsupported",
                "only PDF, PNG, JPEG, WebP, audio (mp3, m4a, wav, webm, ogg, aac) and video (mp4, webm) files are accepted".to_owned(),
            ),
        };
        let body = ApiErrorResponse {
            code,
            status: status.as_u16(),
            message,
        };
        (status, Json(body)).into_response()
    }
}
