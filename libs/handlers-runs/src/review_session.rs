use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_common::{CardId, SessionId};
use matos_handlers::{ApiError, AppState, Caller, RunnerHandle};
use matos_runner_protocol::Job;
use serde::Deserialize;

use crate::list_sessions::SessionResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/sessions/{session_id}/review")]
pub struct ReviewSessionPath {
    pub card_id: CardId,
    pub session_id: SessionId,
}

#[utoipa::path(
    post,
    path = "/api/v1/cards/{card_id}/sessions/{session_id}/review",
    operation_id = "reviewCardSession",
    tag = super::RUNNERS_TAG,
    params(
        ("card_id" = CardId, Path, description = "Card identifier"),
        ("session_id" = SessionId, Path, description = "Session identifier"),
    ),
    responses(
        (status = 202, description = "Another agent reviews the session's committed work, read-only in its working copy; its verdict lands on the session and as a comment on the card. With RUNNER_REVIEW=on, its objections go back to the author", body = SessionResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller may not start the card's agent", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card, or no such session on it", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "The session is closed, has not worked yet, or has a turn going; no independent reviewer is signed in on its runner; or runners are not enabled", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    ReviewSessionPath {
        card_id,
        session_id,
    }: ReviewSessionPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    runner: Option<Extension<RunnerHandle>>,
) -> Result<(axum::http::StatusCode, Json<SessionResponse>), ApiError> {
    let Some(Extension(RunnerHandle(runners))) = runner else {
        return Err(ApiError::Conflict(
            "les sessions se relisent sur les runners : AGENT_EXECUTOR=runner n'est pas actif"
                .into(),
        ));
    };
    let requested = state
        .usecase
        .request_session_review(caller.subject(), card_id, session_id, &runners.settings)
        .await?;
    let run_id = requested.queued.run_id;
    if let Err(error) = runners
        .jobs
        .send(Job::TurnStart(requested.queued.turn))
        .await
    {
        // The run stays queued: the liveness check fails it, and the loop
        // then waits for a decision.
        tracing::warn!(%run_id, %error, "the review did not reach its runner");
    }
    Ok((
        axum::http::StatusCode::ACCEPTED,
        Json(requested.session.into()),
    ))
}
