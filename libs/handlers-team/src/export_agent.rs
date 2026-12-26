use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_common::AgentId;
use matos_handlers::{ApiError, AppState, Caller};
use serde::Deserialize;

use crate::agent_bundle::AgentBundleDto;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/team/agents/{agent_id}/export")]
pub struct ExportTeamAgentPath {
    pub agent_id: AgentId,
}

#[utoipa::path(
    get,
    path = "/api/v1/team/agents/{agent_id}/export",
    operation_id = "exportTeamAgent",
    tag = super::TAG,
    params(("agent_id" = AgentId, Path, description = "Agent identifier")),
    responses(
        (status = 200, description = "The agent as a file another organization can import, without its provider keys, memory or history", body = AgentBundleDto),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the read of the agent or of the skills", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such agent in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    ExportTeamAgentPath { agent_id }: ExportTeamAgentPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<AgentBundleDto>, ApiError> {
    let bundle = state
        .usecase
        .export_crew_agent(caller.subject(), agent_id)
        .await?;
    Ok(Json(bundle.into()))
}
