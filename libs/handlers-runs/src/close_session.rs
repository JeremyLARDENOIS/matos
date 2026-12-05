use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_common::{CardId, SessionId};
use matos_handlers::{ApiError, AppState, Caller};
use serde::Deserialize;

use crate::list_sessions::SessionResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/sessions/{session_id}/close")]
pub struct CloseSessionPath {
    pub card_id: CardId,
    pub session_id: SessionId,
}

#[utoipa::path(
    post,
    path = "/api/v1/cards/{card_id}/sessions/{session_id}/close",
    operation_id = "closeCardSession",
    tag = super::RUNNERS_TAG,
    params(
        ("card_id" = CardId, Path, description = "Card identifier"),
        ("session_id" = SessionId, Path, description = "Session identifier"),
    ),
    responses(
        (status = 200, description = "The session is closed: the card's next turn opens a new one, with a new working copy and branch", body = SessionResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller may not start the card's agent", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card, or no such session on it", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "The session is not active, or one of its turns is queued or running", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    CloseSessionPath {
        card_id,
        session_id,
    }: CloseSessionPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<SessionResponse>, ApiError> {
    let session = state
        .usecase
        .close_card_session(caller.subject(), card_id, session_id)
        .await?;
    Ok(Json(session.into()))
}
