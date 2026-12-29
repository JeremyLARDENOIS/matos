use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_common::CardId;
use matos_core::domain::diff_note::{DiffNoteId, service::EditDiffNote};
use matos_handlers::{ApiError, AppState, Caller};
use serde::Deserialize;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::response::{DiffNoteResponse, DiffNoteStatusDto};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/diff-notes/{note_id}")]
pub struct DiffNotePath {
    pub card_id: CardId,
    pub note_id: Uuid,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PatchDiffNoteRequest {
    /// A draft's new body.
    #[serde(default)]
    pub body: Option<String>,
    /// A draft's new first line.
    #[serde(default)]
    pub start_line: Option<i32>,
    /// A draft's new last line.
    #[serde(default)]
    pub end_line: Option<i32>,
    /// Only `resolved`, on a sent note, alone.
    #[serde(default)]
    pub status: Option<DiffNoteStatusDto>,
}

#[utoipa::path(
    patch,
    path = "/api/v1/cards/{card_id}/diff-notes/{note_id}",
    operation_id = "patchDiffNote",
    tag = super::TAG,
    params(
        ("card_id" = CardId, Path, description = "Card identifier"),
        ("note_id" = Uuid, Path, description = "Note identifier"),
    ),
    request_body = PatchDiffNoteRequest,
    responses(
        (status = 200, description = "The note: a draft of the caller edited, or a sent note resolved by any member", body = DiffNoteResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "An agent caller, or the draft of another member", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such note on the card", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "Editing a sent note, or resolving a draft", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "Nothing to change, bad lines or body, or a status other than `resolved`", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    DiffNotePath { card_id, note_id }: DiffNotePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<PatchDiffNoteRequest>,
) -> Result<Json<DiffNoteResponse>, ApiError> {
    let note = state
        .usecase
        .edit_diff_note(
            caller.subject(),
            card_id,
            DiffNoteId(note_id),
            EditDiffNote {
                body: request.body,
                start_line: request.start_line,
                end_line: request.end_line,
                status: request.status.map(Into::into),
            },
        )
        .await?;
    Ok(Json(note.into()))
}
