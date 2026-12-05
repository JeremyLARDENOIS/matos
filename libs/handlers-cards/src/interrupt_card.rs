use axum::{Extension, Json, extract::State, http::StatusCode};
use axum_extra::routing::TypedPath;
use matos_common::CardId;
use matos_handlers::{ApiError, AppState, Caller, RunnerHandle};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    auto_run::{AgentRunOutcome, Handoff, cancel_active_runs, hand_off},
    execute_card::CodeHostHandle,
};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/interrupt")]
pub struct InterruptCardPath {
    pub card_id: CardId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct InterruptCardResponse {
    /// Whether the agent started again on the whole thread, or why not
    /// (`cancel_forbidden` or `cancel_failed` when the run could not be stopped).
    pub agent_run: Option<AgentRunOutcome>,
}

#[utoipa::path(
    post,
    path = "/api/v1/cards/{card_id}/interrupt",
    operation_id = "interruptCard",
    tag = super::TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    responses(
        (status = 200, description = "The card's active run is stopped and its agent starts again, reading the replies posted since", body = InterruptCardResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "An agent caller", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    InterruptCardPath { card_id }: InterruptCardPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Extension(CodeHostHandle(github)): Extension<CodeHostHandle>,
    runner: Option<Extension<RunnerHandle>>,
) -> Result<(StatusCode, Json<InterruptCardResponse>), ApiError> {
    let runner = runner.map(|Extension(runner)| runner);
    if caller.subject().actor.is_some() {
        return Err(ApiError::Forbidden(Some(
            "agents cannot interrupt a run".into(),
        )));
    }
    let agent_run = match cancel_active_runs(&state, runner.as_ref(), &caller, card_id).await {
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
    };
    Ok((StatusCode::OK, Json(InterruptCardResponse { agent_run })))
}
