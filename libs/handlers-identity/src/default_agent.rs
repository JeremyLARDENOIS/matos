use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_common::AgentId;
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath)]
#[typed_path("/api/v1/organization/default-agent")]
pub struct DefaultAgentPath;

#[derive(Debug, Serialize, ToSchema)]
pub struct DefaultAgentResponse {
    /// The agent a new task starts with; null when none is set.
    pub agent_id: Option<AgentId>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetDefaultAgentRequest {
    /// An agent of the organization that is not archived; null clears it.
    pub agent_id: Option<AgentId>,
}

#[utoipa::path(
    get,
    path = "/api/v1/organization/default-agent",
    operation_id = "getDefaultAgent",
    tag = super::TAG,
    responses(
        (status = 200, description = "The agent new tasks start with, or null", body = DefaultAgentResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn get_handler(
    _: DefaultAgentPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<DefaultAgentResponse>, ApiError> {
    let agent_id = state.usecase.default_agent(caller.organization.id).await?;
    Ok(Json(DefaultAgentResponse { agent_id }))
}

#[utoipa::path(
    put,
    path = "/api/v1/organization/default-agent",
    operation_id = "setDefaultAgent",
    tag = super::TAG,
    request_body = SetDefaultAgentRequest,
    responses(
        (status = 200, description = "The agent new tasks now start with", body = DefaultAgentResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is not an administrator", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "The agent is not in the organization or is archived", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn put_handler(
    _: DefaultAgentPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<SetDefaultAgentRequest>,
) -> Result<Json<DefaultAgentResponse>, ApiError> {
    let agent_id = state
        .usecase
        .set_default_agent(caller.subject(), request.agent_id)
        .await?;
    Ok(Json(DefaultAgentResponse { agent_id }))
}
