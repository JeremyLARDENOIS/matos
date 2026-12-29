use axum::{
    Extension, Json,
    extract::{Query, State},
};
use axum_extra::routing::TypedPath;
use matos_common::CardId;
use matos_core::domain::diff_note::DiffNoteStatus;
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::response::DiffNoteResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/diff-notes")]
pub struct DiffNotesPath {
    pub card_id: CardId,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListDiffNotesQuery {
    /// `draft`, `sent` or `resolved`.
    pub status: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DiffNoteListResponse {
    pub items: Vec<DiffNoteResponse>,
}

#[utoipa::path(
    get,
    path = "/api/v1/cards/{card_id}/diff-notes",
    operation_id = "listDiffNotes",
    tag = super::TAG,
    params(
        ("card_id" = CardId, Path, description = "Card identifier"),
        ListDiffNotesQuery,
    ),
    responses(
        (status = 200, description = "The card's sent and resolved notes and the caller's own drafts, oldest first", body = DiffNoteListResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "An unknown status", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    DiffNotesPath { card_id }: DiffNotesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Query(query): Query<ListDiffNotesQuery>,
) -> Result<Json<DiffNoteListResponse>, ApiError> {
    let status = query
        .status
        .as_deref()
        .map(DiffNoteStatus::try_from)
        .transpose()?;
    let notes = state
        .usecase
        .list_diff_notes(caller.subject(), card_id, status)
        .await?;
    Ok(Json(DiffNoteListResponse {
        items: notes.into_iter().map(Into::into).collect(),
    }))
}
