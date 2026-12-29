use axum::{Extension, extract::State, http::StatusCode};
use matos_common::CardId;
use matos_core::domain::diff_note::DiffNoteId;
use matos_handlers::{ApiError, AppState, Caller};

use crate::patch_diff_note::DiffNotePath;

#[utoipa::path(
    delete,
    path = "/api/v1/cards/{card_id}/diff-notes/{note_id}",
    operation_id = "deleteDiffNote",
    tag = super::TAG,
    params(
        ("card_id" = CardId, Path, description = "Card identifier"),
        ("note_id" = uuid::Uuid, Path, description = "Note identifier"),
    ),
    responses(
        (status = 204, description = "The caller's draft is deleted"),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "An agent caller, or the draft of another member", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such note on the card", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "The note was already sent", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    DiffNotePath { card_id, note_id }: DiffNotePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    state
        .usecase
        .delete_diff_note(caller.subject(), card_id, DiffNoteId(note_id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
