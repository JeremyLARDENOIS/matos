use axum::{Extension, Json, extract::State, http::StatusCode};
use axum_extra::routing::TypedPath;
use matos_handlers::{ApiError, AppState, Caller};
use serde::Deserialize;

use crate::{agent_bundle::AgentBundleDto, response::TeamAgentResponse};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/team/agents/import")]
pub struct ImportTeamAgentPath;

#[utoipa::path(
    post,
    path = "/api/v1/team/agents/import",
    operation_id = "importTeamAgent",
    tag = super::TAG,
    request_body = AgentBundleDto,
    responses(
        (status = 201, description = "The new agent: paused, without grant nor provider key, asking before any write; a taken name or slug gets a number", body = TeamAgentResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused to add the agent or one of its skills; agents may not manage the registry", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "The same agent or skill was added meanwhile", body = matos_handlers::errors::ApiErrorResponse),
        (status = 413, description = "The file is over 8 MiB"),
        (status = 422, description = "Not an agent file, another version of the format, or an invalid field", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    _: ImportTeamAgentPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(file): Json<AgentBundleDto>,
) -> Result<(StatusCode, Json<TeamAgentResponse>), ApiError> {
    let agent = state
        .usecase
        .import_crew_agent(caller.subject(), file.try_into()?)
        .await?;
    Ok((StatusCode::CREATED, Json(agent.into())))
}
