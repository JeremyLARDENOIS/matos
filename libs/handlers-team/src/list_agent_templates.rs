use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_handlers::{ApiError, AppState, Caller};

use crate::response::TeamAgentTemplateListResponse;

#[derive(TypedPath)]
#[typed_path("/api/v1/team/agent-templates")]
pub struct TeamAgentTemplatesPath;

#[utoipa::path(
    get,
    path = "/api/v1/team/agent-templates",
    operation_id = "listTeamAgentTemplates",
    tag = super::TAG,
    responses(
        (status = 200, description = "The catalog of agent templates shipped with Matos; a template prefills the creation of an agent and grants nothing", body = TeamAgentTemplateListResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the read; agents have no access to the registry", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    _: TeamAgentTemplatesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<TeamAgentTemplateListResponse>, ApiError> {
    let templates = state.usecase.list_agent_templates(caller.subject()).await?;
    Ok(Json(TeamAgentTemplateListResponse {
        items: templates.into_iter().map(Into::into).collect(),
    }))
}
