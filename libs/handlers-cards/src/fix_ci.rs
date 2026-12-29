use axum::{Extension, Json, extract::State, http::StatusCode};
use axum_extra::routing::TypedPath;
use matos_common::{CardId, RunId};
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{execute_card::CodeHostHandle, run_agent::RunAgentError};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/fix-ci")]
pub struct FixCiPath {
    pub card_id: CardId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FixCiResponse {
    pub run_id: RunId,
    /// The model chosen for this run; null when it runs on the agent's.
    pub model: Option<String>,
    /// The URL of the pull request the run fixes.
    pub pull_request: String,
}

#[utoipa::path(
    post,
    path = "/api/v1/cards/{card_id}/fix-ci",
    operation_id = "fixCardCi",
    tag = super::TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    responses(
        (status = 202, description = "The log of the failing checks of the card's pull request is noted on the card and its agent runs again on the pull request's branch, as the caller; the automatic attempts start over", body = FixCiResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "The refusals of the agent-runs route: github_not_connected, budget_spent, execution_already_active…", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "no_pull_request (no run of the card opened a pull request still open), no_failing_check (no check fails on its head), or a refusal of the agent-runs route", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    FixCiPath { card_id }: FixCiPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Extension(CodeHostHandle(github)): Extension<CodeHostHandle>,
) -> Result<(StatusCode, Json<FixCiResponse>), RunAgentError> {
    match state
        .usecase
        .fix_card_ci(github.as_ref(), caller.subject(), card_id)
        .await?
    {
        Ok(started) => Ok((
            StatusCode::ACCEPTED,
            Json(FixCiResponse {
                run_id: started.run_id,
                model: started.model,
                pull_request: started.pull_request,
            }),
        )),
        Err(refusal) => Err(ApiError::Coded {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: refusal.code(),
            message: refusal.to_string(),
        }
        .into()),
    }
}
