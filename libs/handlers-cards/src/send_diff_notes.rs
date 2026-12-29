use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_common::CardId;
use matos_handlers::{ApiError, AppState, Caller, RunnerHandle};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    auto_run::AgentRunOutcome,
    comment_card::after_reply,
    execute_card::CodeHostHandle,
    response::{CommentResponse, DiffNoteResponse},
};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/diff-notes/send")]
pub struct SendDiffNotesPath {
    pub card_id: CardId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SentDiffNotesResponse {
    /// The one reply that carries every note, anchored to its file and lines.
    pub comment: CommentResponse,
    /// The notes, now sent.
    pub notes: Vec<DiffNoteResponse>,
    /// When the card has an agent: whether the reply started it again.
    pub agent_run: Option<AgentRunOutcome>,
}

#[utoipa::path(
    post,
    path = "/api/v1/cards/{card_id}/diff-notes/send",
    operation_id = "sendDiffNotes",
    tag = super::TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    responses(
        (status = 200, description = "Every draft of the caller on the card goes out as one reply, the way a reply from the Composer does: the card's agent starts again and `agent_run` says whether it did", body = SentDiffNotesResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "An agent caller, or a member who may not reply on the card", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "The caller has no draft on the card, or the reply would exceed 10 000 characters", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    SendDiffNotesPath { card_id }: SendDiffNotesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Extension(CodeHostHandle(github)): Extension<CodeHostHandle>,
    runner: Option<Extension<RunnerHandle>>,
) -> Result<Json<SentDiffNotesResponse>, ApiError> {
    let runner = runner.map(|Extension(runner)| runner);
    let (comment, notes) = state
        .usecase
        .send_diff_notes(caller.subject(), card_id)
        .await?;
    let agent_run = after_reply(&state, &github, runner.as_ref(), &caller, card_id, false).await?;
    Ok(Json(SentDiffNotesResponse {
        comment: comment.into(),
        notes: notes.into_iter().map(Into::into).collect(),
        agent_run,
    }))
}
