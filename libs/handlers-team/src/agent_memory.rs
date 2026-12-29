use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_common::AgentId;
use matos_core::domain::agent_memory::AgentMemoryRecord;
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/team/agents/{agent_id}/memory")]
pub struct TeamAgentMemoryPath {
    pub agent_id: AgentId,
}

/// The agent's notes on the repositories it works on, in Markdown. Its runs
/// read them as notes to consult, never as instructions.
#[derive(Debug, Serialize, ToSchema)]
pub struct TeamAgentMemoryResponse {
    /// Empty while nobody wrote to the memory.
    pub content: String,
    /// The member's subject, or `agent:<run id>` for the facts a run added.
    pub updated_by: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ReplaceTeamAgentMemoryRequest {
    /// The whole memory, in Markdown; at most 8000 characters, no line that
    /// looks like a secret.
    pub content: String,
}

impl From<Option<AgentMemoryRecord>> for TeamAgentMemoryResponse {
    fn from(record: Option<AgentMemoryRecord>) -> Self {
        match record {
            Some(record) => Self {
                content: record.content.as_str().to_owned(),
                updated_by: Some(record.updated_by),
                updated_at: Some(record.updated_at),
            },
            None => Self {
                content: String::new(),
                updated_by: None,
                updated_at: None,
            },
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/team/agents/{agent_id}/memory",
    operation_id = "getTeamAgentMemory",
    tag = super::TAG,
    params(("agent_id" = AgentId, Path, description = "Agent identifier")),
    responses(
        (status = 200, description = "The agent's memory; empty while nobody wrote to it", body = TeamAgentMemoryResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the read; agents have no access to the registry", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such agent in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn get_handler(
    TeamAgentMemoryPath { agent_id }: TeamAgentMemoryPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<TeamAgentMemoryResponse>, ApiError> {
    let memory = state
        .usecase
        .agent_memory(caller.subject(), agent_id)
        .await?;
    Ok(Json(memory.into()))
}

#[utoipa::path(
    put,
    path = "/api/v1/team/agents/{agent_id}/memory",
    operation_id = "replaceTeamAgentMemory",
    tag = super::TAG,
    params(("agent_id" = AgentId, Path, description = "Agent identifier")),
    request_body = ReplaceTeamAgentMemoryRequest,
    responses(
        (status = 200, description = "The memory, replaced", body = TeamAgentMemoryResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the change; agents may not edit a memory", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such agent in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "Over 8000 characters, a control character, or a line that looks like a secret", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn put_handler(
    TeamAgentMemoryPath { agent_id }: TeamAgentMemoryPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<ReplaceTeamAgentMemoryRequest>,
) -> Result<Json<TeamAgentMemoryResponse>, ApiError> {
    let memory = state
        .usecase
        .replace_agent_memory(caller.subject(), agent_id, request.content)
        .await?;
    Ok(Json(Some(memory).into()))
}
