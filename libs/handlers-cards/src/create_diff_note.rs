use axum::{Extension, Json, extract::State, http::StatusCode};
use matos_common::{CardId, RunId};
use matos_core::domain::diff_note::{Side, service::CreateDiffNote};
use matos_handlers::{ApiError, AppState, Caller};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::{
    list_diff_notes::DiffNotesPath,
    response::{DiffNoteResponse, DiffNoteSideDto},
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateDiffNoteRequest {
    /// The run whose diff is commented; one of the card's runs.
    #[serde(default)]
    pub run_id: Option<RunId>,
    /// The step of that run, its checkpoint number from 1.
    #[serde(default)]
    pub step_id: Option<i32>,
    /// `owner/name`, for a run over several repositories.
    #[serde(default)]
    pub repository: Option<String>,
    /// 1 to 1 024 characters.
    pub path: String,
    /// From 1.
    pub start_line: i32,
    /// From `start_line`.
    pub end_line: i32,
    pub side: DiffNoteSideDto,
    /// Not empty once trimmed, 4 000 characters at most.
    pub body: String,
}

#[utoipa::path(
    post,
    path = "/api/v1/cards/{card_id}/diff-notes",
    operation_id = "createDiffNote",
    tag = super::TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    request_body = CreateDiffNoteRequest,
    responses(
        (status = 201, description = "A draft note, signed by the caller, seen only by them until sent", body = DiffNoteResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "An agent caller, or a member who may not reply on the card", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "Bad lines, path, side, repository or body, or a run of another card", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    DiffNotesPath { card_id }: DiffNotesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<CreateDiffNoteRequest>,
) -> Result<(StatusCode, Json<DiffNoteResponse>), ApiError> {
    let note = state
        .usecase
        .create_diff_note(
            caller.subject(),
            card_id,
            CreateDiffNote {
                run_id: request.run_id,
                step_id: request.step_id,
                repository: request.repository,
                path: request.path,
                start_line: request.start_line,
                end_line: request.end_line,
                side: Side::from(request.side).as_str().to_owned(),
                body: request.body,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(note.into())))
}
