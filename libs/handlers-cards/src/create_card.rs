use axum::{Extension, Json, extract::State, http::StatusCode};
use matos_common::{CardId, ClientId, ProjectId};
use matos_core::{
    RouteCard,
    domain::{
        attachment::AttachmentId,
        card::{Card, attributes::Priority, service::CreateTask},
        execution::RepositoryRef,
        routing::ports::TaskRouter,
    },
};
use matos_handlers::{ApiError, AppState, Caller, RunnerHandle};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    auto_run::{AgentRunOutcome, Handoff, hand_off},
    execute_card::CodeHostHandle,
    list_cards::CardsPath,
    response::{CardResponse, PriorityDto},
    routing::{AgentAssignee, RoutingResponse, TaskRouting},
    run_agent::checked_model,
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateCardRequest {
    pub title: String,
    pub description: Option<String>,
    pub project_id: Option<ProjectId>,
    pub client_id: Option<ClientId>,
    /// Normal when absent.
    pub priority: Option<PriorityDto>,
    /// An active agent of the team registry, or `auto`: the Routeur picks
    /// one of the specialized agents the caller could pick by hand (the
    /// Généraliste when it cannot). The Généraliste when absent and `model`
    /// is given.
    #[schema(value_type = Option<String>, example = "auto")]
    pub assignee_agent_id: Option<AgentAssignee>,
    /// Makes the card a subtask; the nesting stops at three levels.
    pub parent_id: Option<CardId>,
    /// `owner/name`, any repository the GitHub installation reaches: where
    /// the agent works on this task, whatever its `repository_grants`. When
    /// absent, the agent works on the repositories it is granted.
    #[serde(default)]
    pub repository: Option<String>,
    /// `owner/name` of other repositories the agent modifies as well on this
    /// task, whatever its `repository_grants`: at most 4, distinct, and not
    /// `repository`.
    #[serde(default)]
    pub extra_repositories: Vec<String>,
    #[serde(default)]
    pub attachment_ids: Vec<Uuid>,
    /// The model of every run of the agent on the card, in place of the
    /// agent's; its harness follows from it. Without `assignee_agent_id`, the
    /// card goes to the Généraliste. Refused with `model_not_available`, and
    /// nothing is created, unless a harness whose provider the caller or the
    /// organization connected serves it.
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedCardResponse {
    #[serde(flatten)]
    pub card: CardResponse,
    /// With an agent: whether it started on the card.
    pub agent_run: Option<AgentRunOutcome>,
    /// With `assignee_agent_id: "auto"`: the agent chosen and why.
    pub routing: Option<RoutingResponse>,
}

fn task_of(card: &Card) -> &str {
    match card.description.trim() {
        "" => card.title.as_str(),
        description => description,
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/cards",
    operation_id = "createCard",
    tag = super::TAG,
    request_body = CreateCardRequest,
    responses(
        (status = 201, description = "The new card, in the todo column; with an agent, the agent starts on it, writes off (each write asks for an approval), and `agent_run` says whether it did; with `auto`, `routing` names the agent chosen and why", body = CreatedCardResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "Only a human may create a card by hand", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "model_not_available (no harness with a connected provider serves `model`), an invalid title or description, an unknown or archived client, project or agent, a parent that is not in the organization, or a nesting over three levels", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<R: TaskRouter + 'static>(
    _: CardsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Extension(CodeHostHandle(github)): Extension<CodeHostHandle>,
    Extension(routing): Extension<TaskRouting<R>>,
    runner: Option<Extension<RunnerHandle>>,
    Json(request): Json<CreateCardRequest>,
) -> Result<(StatusCode, Json<CreatedCardResponse>), ApiError> {
    let runner = runner.map(|Extension(runner)| runner);
    let repository = request
        .repository
        .as_deref()
        .map(str::parse::<RepositoryRef>)
        .transpose()?;
    let extra_repositories = request
        .extra_repositories
        .iter()
        .map(|extra| extra.parse())
        .collect::<Result<Vec<RepositoryRef>, _>>()?;
    let model = checked_model(&state, &caller, request.model).await?;
    let auto = request.assignee_agent_id == Some(AgentAssignee::Auto);
    let assignee_agent = match (request.assignee_agent_id, &model) {
        (Some(AgentAssignee::Agent(agent)), _) => Some(agent),
        (Some(AgentAssignee::Auto), _) | (None, None) => None,
        (None, Some(_)) => Some(
            state
                .usecase
                .ensure_generalist(caller.organization.id)
                .await?
                .id,
        ),
    };
    let card = state
        .usecase
        .create_task(
            caller.subject(),
            CreateTask {
                title: request.title,
                description: request.description.unwrap_or_default(),
                priority: request.priority.map_or(Priority::Normal, Into::into),
                client: request.client_id,
                project: request.project_id,
                assignee_agent,
                parent: request.parent_id,
                repositories: repository
                    .iter()
                    .chain(&extra_repositories)
                    .cloned()
                    .map(String::from)
                    .collect(),
                model: model.clone(),
                attachment_ids: request
                    .attachment_ids
                    .iter()
                    .copied()
                    .map(AttachmentId)
                    .collect(),
            },
        )
        .await?;
    let (card, routed) = if auto {
        let routed = state
            .usecase
            .route_card(
                caller.subject(),
                RouteCard {
                    card_id: card.id,
                    expected_version: card.version,
                    task: task_of(&card).to_owned(),
                    repositories: repository
                        .iter()
                        .chain(&extra_repositories)
                        .cloned()
                        .collect(),
                },
                routing.router.as_ref(),
                &routing.prices,
            )
            .await?;
        (routed.card, Some(routed.routing))
    } else {
        (card, None)
    };
    let attachments = state
        .usecase
        .card_attachments(caller.subject(), card.id)
        .await?;
    let agent_run = match card.attributes.assignee_agent_id {
        Some(_) => {
            hand_off(
                &state,
                &github,
                runner.as_ref(),
                &caller,
                card.id,
                Handoff::Created {
                    repository,
                    extra_repositories,
                    model,
                },
            )
            .await
        }
        None => None,
    };
    Ok((
        StatusCode::CREATED,
        Json(CreatedCardResponse {
            card: CardResponse::from(card).with_attachments(&attachments),
            agent_run,
            routing: routed.as_ref().map(RoutingResponse::from),
        }),
    ))
}
