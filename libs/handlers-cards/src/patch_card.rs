use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use chrono::NaiveDate;
use matos_common::{AgentId, CardId, ClientId, ProjectId};
use matos_core::domain::{card::edit::EditCard, client::links::Change};
use matos_handlers::{ApiError, AppState, Caller, Patch, RunnerHandle};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    auto_run::{AgentRunOutcome, Handoff, hand_off},
    execute_card::CodeHostHandle,
    response::{CardResponse, CriterionDto, EstimateDto, PriorityDto},
    run_agent::checked_model,
};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}")]
pub struct PatchCardPath {
    pub card_id: CardId,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PatchCardRequest {
    pub expected_version: i32,
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub title: Patch<String>,
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub description: Patch<String>,
    #[serde(default)]
    #[schema(value_type = Option<Vec<CriterionDto>>)]
    pub acceptance_criteria: Patch<Vec<CriterionDto>>,
    #[serde(default)]
    #[schema(value_type = Option<PriorityDto>)]
    pub priority: Patch<PriorityDto>,
    #[serde(default)]
    #[schema(value_type = Option<String>, format = Date)]
    pub due_date: Patch<NaiveDate>,
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub assignee_subject: Patch<String>,
    #[serde(default)]
    #[schema(value_type = Option<Vec<String>>)]
    pub labels: Patch<Vec<String>>,
    #[serde(default)]
    #[schema(value_type = Option<Vec<String>>)]
    pub repositories: Patch<Vec<String>>,
    #[serde(default)]
    #[schema(value_type = Option<EstimateDto>)]
    pub estimate: Patch<EstimateDto>,
    #[serde(default)]
    #[schema(value_type = Option<ClientId>)]
    pub client_id: Patch<ClientId>,
    #[serde(default)]
    #[schema(value_type = Option<ProjectId>)]
    pub project_id: Patch<ProjectId>,
    #[serde(default)]
    #[schema(value_type = Option<AgentId>)]
    pub assignee_agent_id: Patch<AgentId>,
    /// The model of every run of the agent on the card from the next one on,
    /// in place of the agent's; null goes back to the agent's. Assigning
    /// another agent clears it unless it is given as well.
    #[serde(default)]
    #[schema(value_type = Option<String>)]
    pub model: Patch<String>,
    #[serde(default)]
    #[schema(value_type = Option<CardId>)]
    pub parent_id: Patch<CardId>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PatchedCardResponse {
    #[serde(flatten)]
    pub card: CardResponse,
    /// When the change assigned an agent: whether it started on the card.
    pub agent_run: Option<AgentRunOutcome>,
}

#[utoipa::path(
    patch,
    path = "/api/v1/cards/{card_id}",
    operation_id = "patchCard",
    tag = super::TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    request_body = PatchCardRequest,
    responses(
        (status = 200, description = "The card as edited; absent fields are unchanged, null clears a field (a priority goes back to normal, a title cannot be cleared); assigning an agent starts it on the card, and `agent_run` says whether it did", body = PatchedCardResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the change; agents may never edit a card through this route", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "The card changed since it was read", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "model_not_available (no harness with a connected provider serves `model`), an invalid value (criteria, labels, title), an assignee who is not a member, an unknown or archived client or project, one of another organization, a client that is not the project's, an unknown or archived agent, or a parent that would make a loop, is not in the organization or nests over three levels", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    PatchCardPath { card_id }: PatchCardPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Extension(CodeHostHandle(github)): Extension<CodeHostHandle>,
    runner: Option<Extension<RunnerHandle>>,
    Json(request): Json<PatchCardRequest>,
) -> Result<Json<PatchedCardResponse>, ApiError> {
    let runner = runner.map(|Extension(runner)| runner);
    let assigned = matches!(request.assignee_agent_id, Patch::Value(_));
    let model = match request.model.change() {
        Change::Set(model) => checked_model(&state, &caller, Some(model))
            .await?
            .map_or(Change::Keep, Change::Set),
        unchecked => unchecked,
    };
    let card = state
        .usecase
        .edit_card(
            caller.subject(),
            card_id,
            EditCard {
                expected_version: request.expected_version,
                title: request.title.change(),
                description: request.description.change(),
                acceptance_criteria: match request.acceptance_criteria.change() {
                    Change::Set(criteria) => {
                        Change::Set(criteria.into_iter().map(Into::into).collect())
                    }
                    Change::Keep => Change::Keep,
                    Change::Clear => Change::Clear,
                },
                priority: map_change(request.priority.change()),
                due_date: request.due_date.change(),
                assignee_subject: request.assignee_subject.change(),
                labels: request.labels.change(),
                repositories: request.repositories.change(),
                estimate: map_change(request.estimate.change()),
                client: request.client_id.change(),
                project: request.project_id.change(),
                assignee_agent: request.assignee_agent_id.change(),
                model,
                parent: request.parent_id.change(),
            },
        )
        .await?;
    let agent_run = if assigned {
        hand_off(
            &state,
            &github,
            runner.as_ref(),
            &caller,
            card.id,
            Handoff::Assigned,
        )
        .await
    } else {
        None
    };
    Ok(Json(PatchedCardResponse {
        card: card.into(),
        agent_run,
    }))
}

fn map_change<T, U: From<T>>(change: Change<T>) -> Change<U> {
    match change {
        Change::Keep => Change::Keep,
        Change::Clear => Change::Clear,
        Change::Set(value) => Change::Set(value.into()),
    }
}
