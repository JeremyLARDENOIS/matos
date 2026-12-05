use axum::{Extension, Json, extract::State, http::StatusCode};
use axum_extra::routing::TypedPath;
use matos_common::CardId;
use matos_core::domain::attachment::AttachmentId;
use matos_handlers::{ApiError, AppState, Caller, RunnerHandle};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auto_run::{AgentRunOutcome, Handoff, cancel_active_runs, hand_off},
    execute_card::CodeHostHandle,
    response::CommentResponse,
};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/comments")]
pub struct CommentCardPath {
    pub card_id: CardId,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CommentCardRequest {
    /// Not empty once trimmed, 10 000 characters at most.
    pub body: String,
    /// Stops the card's active run before the agent reads the thread again.
    /// `agent_run.skipped` is `cancel_forbidden` or `cancel_failed` when it
    /// could not; the comment is posted either way.
    #[serde(default)]
    pub interrupt: bool,
    #[serde(default)]
    pub attachment_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PostedCommentResponse {
    #[serde(flatten)]
    pub comment: CommentResponse,
    /// When the card has an agent: whether the reply started it again.
    pub agent_run: Option<AgentRunOutcome>,
}

#[utoipa::path(
    post,
    path = "/api/v1/cards/{card_id}/comments",
    operation_id = "commentCard",
    tag = super::TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    request_body = CommentCardRequest,
    responses(
        (status = 201, description = "The comment, signed by the caller; on a card with an agent, the agent starts again and reads the whole thread, and `agent_run` says whether it did", body = PostedCommentResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "An agent caller: agents comment through the MCP server", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "The comment is empty or longer than 10 000 characters", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    CommentCardPath { card_id }: CommentCardPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Extension(CodeHostHandle(github)): Extension<CodeHostHandle>,
    runner: Option<Extension<RunnerHandle>>,
    Json(request): Json<CommentCardRequest>,
) -> Result<(StatusCode, Json<PostedCommentResponse>), ApiError> {
    let runner = runner.map(|Extension(runner)| runner);
    let subject = caller.subject();
    if subject.actor.is_some() {
        return Err(ApiError::Forbidden(Some(
            "agents comment through the MCP server".into(),
        )));
    }
    let attachment_ids = request
        .attachment_ids
        .iter()
        .copied()
        .map(AttachmentId)
        .collect();
    let (comment, attachments) = state
        .usecase
        .comment_card_attached(subject.clone(), card_id, request.body, attachment_ids)
        .await?;
    state
        .usecase
        .withdraw_pending_plans(subject.organization_id, card_id)
        .await?;
    let agent_run = if request.interrupt {
        match cancel_active_runs(&state, runner.as_ref(), &caller, card_id).await {
            Ok(()) => {
                hand_off(
                    &state,
                    &github,
                    runner.as_ref(),
                    &caller,
                    card_id,
                    Handoff::Replied,
                )
                .await
            }
            Err(outcome) => Some(outcome),
        }
    } else {
        hand_off(
            &state,
            &github,
            runner.as_ref(),
            &caller,
            card_id,
            Handoff::Replied,
        )
        .await
    };
    Ok((
        StatusCode::CREATED,
        Json(PostedCommentResponse {
            comment: CommentResponse::from(comment).with_attachments(&attachments),
            agent_run,
        }),
    ))
}
