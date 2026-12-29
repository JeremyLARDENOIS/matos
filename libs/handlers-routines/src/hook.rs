use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use axum_extra::routing::TypedPath;
use matos_core::domain::routine::service::RoutineHookRefusal;
use matos_handlers::{ApiError, AppState, errors::ApiErrorResponse};
use serde::Deserialize;

use crate::response::RoutineRunResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/hooks/routines/{token}")]
pub struct RoutineHookPath {
    pub token: String,
}

#[derive(Debug)]
pub enum HookError {
    Api(ApiError),
    Refused(RoutineHookRefusal),
}

impl From<ApiError> for HookError {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl From<matos_common::CoreError> for HookError {
    fn from(error: matos_common::CoreError) -> Self {
        Self::Api(error.into())
    }
}

impl IntoResponse for HookError {
    fn into_response(self) -> Response {
        match self {
            Self::Api(error) => error.into_response(),
            Self::Refused(refusal) => {
                let status = StatusCode::TOO_MANY_REQUESTS;
                let body = ApiErrorResponse {
                    code: match refusal {
                        RoutineHookRefusal::RateLimited => "rate_limited",
                    },
                    status: status.as_u16(),
                    message: refusal.to_string(),
                };
                (status, [("retry-after", "60")], Json(body)).into_response()
            }
        }
    }
}

#[utoipa::path(
    post,
    path = "/hooks/routines/{token}",
    operation_id = "triggerRoutine",
    tag = super::TAG,
    params(("token" = String, Path, description = "The webhook trigger's token")),
    responses(
        (status = 202, description = "The passage: card created and agent run started, or queued or skipped when the previous card is still open, as the routine's if_open says. The body of the request is ignored", body = RoutineRunResponse),
        (status = 404, description = "No enabled webhook trigger of an active routine has this token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 429, description = "The trigger passed too many times in the last minute", body = matos_handlers::errors::ApiErrorResponse),
    ),
)]
pub async fn trigger_routine(
    RoutineHookPath { token }: RoutineHookPath,
    State(state): State<AppState>,
) -> Result<(StatusCode, Json<RoutineRunResponse>), HookError> {
    let run = state
        .usecase
        .receive_routine_hook(&token)
        .await?
        .map_err(HookError::Refused)?;
    Ok((StatusCode::ACCEPTED, Json(run.into())))
}
