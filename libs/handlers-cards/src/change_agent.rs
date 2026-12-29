use axum::{Extension, Json, extract::State, http::StatusCode};
use axum_extra::routing::TypedPath;
use matos_common::{AgentId, CardId};
use matos_core::domain::agent_task::AgentRunRefusal;
use matos_handlers::{ApiError, AppState, Caller, RunnerHandle};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    auto_run::{AgentRunOutcome, Handoff, cancel_active_runs, hand_off},
    execute_card::CodeHostHandle,
    routing::RoutingResponse,
};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/routing/change")]
pub struct ChangeAgentPath {
    pub card_id: CardId,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ChangeAgentRequest {
    /// The agent the member picks instead of the routed one.
    pub agent_id: AgentId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ChangedAgentResponse {
    /// The trace, which keeps the routed choice and the member's.
    pub routing: RoutingResponse,
    /// Whether the picked agent started on the card.
    pub agent_run: Option<AgentRunOutcome>,
}

fn refused(refusal: AgentRunRefusal) -> ApiError {
    ApiError::Coded {
        status: StatusCode::UNPROCESSABLE_ENTITY,
        code: refusal.code(),
        message: refusal.to_string(),
    }
}

fn not_stopped(outcome: AgentRunOutcome) -> ApiError {
    match outcome.skipped.as_deref() {
        Some("cancel_forbidden") => ApiError::Forbidden(Some(
            "only the member who started the run or an admin can stop it".into(),
        )),
        _ => ApiError::ConflictCode {
            code: "cancel_failed",
            message: "the routed run could not be stopped".into(),
        },
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/cards/{card_id}/routing/change",
    operation_id = "changeCardAgent",
    tag = super::TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    request_body = ChangeAgentRequest,
    responses(
        (status = 200, description = "The routed run is stopped and the picked agent starts on the card through the usual path; the trace keeps both choices", body = ChangedAgentResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "An agent caller, or the caller may not stop the routed run", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card or agent in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "cancel_failed: the routed run could not be stopped", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "card_not_routed (the card was not sent with `auto`), agent_archived or agent_paused", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    ChangeAgentPath { card_id }: ChangeAgentPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Extension(CodeHostHandle(github)): Extension<CodeHostHandle>,
    runner: Option<Extension<RunnerHandle>>,
    Json(request): Json<ChangeAgentRequest>,
) -> Result<Json<ChangedAgentResponse>, ApiError> {
    let runner = runner.map(|Extension(runner)| runner);
    if caller.subject().actor.is_some() {
        return Err(ApiError::Forbidden(Some(
            "agents cannot change the agent of a card".into(),
        )));
    }
    if state
        .usecase
        .card_routing(caller.subject(), card_id)
        .await?
        .is_none()
    {
        return Err(ApiError::Coded {
            status: StatusCode::UNPROCESSABLE_ENTITY,
            code: "card_not_routed",
            message: "the card was not sent with « Automatique »".into(),
        });
    }
    let agent = state
        .usecase
        .get_crew_agent(caller.subject(), request.agent_id)
        .await?;
    if agent.archived {
        return Err(refused(AgentRunRefusal::AgentArchived));
    }
    if agent.paused {
        return Err(refused(AgentRunRefusal::AgentPaused));
    }
    cancel_active_runs(&state, runner.as_ref(), &caller, card_id)
        .await
        .map_err(not_stopped)?;
    let routed = state
        .usecase
        .change_card_agent(caller.subject(), card_id, agent.id)
        .await?;
    let agent_run = hand_off(
        &state,
        &github,
        runner.as_ref(),
        &caller,
        card_id,
        Handoff::Assigned,
    )
    .await;
    Ok(Json(ChangedAgentResponse {
        routing: RoutingResponse::from(&routed.routing),
        agent_run,
    }))
}
