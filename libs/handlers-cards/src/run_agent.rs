use axum::{
    Extension, Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use axum_extra::routing::TypedPath;
use matos_common::{CardId, CoreError, RunId};
use matos_core::{
    RunDelegation,
    domain::{
        agent_task::{
            AgentRunError, AgentRunRefusal, ExtraRepositories, RepositoryTarget, StartAgentRun,
        },
        authorization::Subject,
        card::edit::EditCard,
        client::links::Change,
        execution::{RepositoryRef, ports::CodeHost},
        session::ports::StaleTurn,
    },
};
use matos_github::GithubApps;
use matos_handlers::{ApiError, AppState, Caller, RunnerHandle, errors::ApiErrorResponse};
use matos_runner_protocol::Job;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::execute_card::CodeHostHandle;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/agent-runs")]
pub struct RunAgentPath {
    pub card_id: CardId,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RunAgentRequest {
    pub expected_version: i32,
    /// Without a repository: lets the agent's connectors write. With one:
    /// `false` runs a read-only audit that files a report, `true` lets it push
    /// a branch and open a draft pull request.
    #[serde(default)]
    pub allow_writes: bool,
    /// `owner/name`: runs the agent in the executor on this repository, one
    /// of the agent's `repository_grants` or of the task's `repositories`,
    /// instead of with its connectors.
    #[serde(default)]
    pub repository: Option<String>,
    /// The branch to check out; the repository's default branch when absent.
    /// Ignored without `repository`.
    #[serde(default)]
    pub base_branch: Option<String>,
    /// `owner/name` of other repositories the run modifies as well, each one
    /// of the agent's `repository_grants` or of the task's `repositories`: at
    /// most 4, distinct, and not `repository`. Each gets the same branch and its own draft pull
    /// request. Ignored without `repository`.
    #[serde(default)]
    pub extra_repositories: Vec<String>,
    /// The model of this run only, in place of the agent's; its harness
    /// follows from it. It must be served by a harness whose provider the
    /// caller or the organization connected, or the run is refused with
    /// `model_not_available`.
    #[serde(default)]
    pub model: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RunAgentResponse {
    pub run_id: RunId,
    /// The model chosen for this run; null when it runs on the agent's.
    pub model: Option<String>,
}

#[derive(Debug)]
pub enum RunAgentError {
    Api(ApiError),
    Refused(AgentRunRefusal),
}

impl From<AgentRunError> for RunAgentError {
    fn from(error: AgentRunError) -> Self {
        match error {
            AgentRunError::Core(error) => Self::Api(error.into()),
            AgentRunError::Refused(refusal) => Self::Refused(refusal),
        }
    }
}

impl From<ApiError> for RunAgentError {
    fn from(error: ApiError) -> Self {
        Self::Api(error)
    }
}

impl From<AgentRunRefusal> for RunAgentError {
    fn from(refusal: AgentRunRefusal) -> Self {
        Self::Refused(refusal)
    }
}

pub(crate) fn with_extra_repositories(
    mut target: RepositoryTarget,
    extras: &[String],
) -> Result<RepositoryTarget, RunAgentError> {
    let extras = extras
        .iter()
        .map(|extra| extra.parse())
        .collect::<Result<Vec<RepositoryRef>, CoreError>>()?;
    target.extra_repositories = ExtraRepositories::new(&target.repository, extras)?;
    Ok(target)
}

impl From<CoreError> for RunAgentError {
    fn from(error: CoreError) -> Self {
        Self::Api(error.into())
    }
}

fn status_of(refusal: &AgentRunRefusal) -> StatusCode {
    match refusal {
        AgentRunRefusal::NotConnected(_)
        | AgentRunRefusal::IdentityNotActive
        | AgentRunRefusal::NoProvider
        | AgentRunRefusal::ProviderNotUsable(_)
        | AgentRunRefusal::GithubNotConnected
        | AgentRunRefusal::ExecutorDisabled(_)
        | AgentRunRefusal::BudgetSpent(_)
        | AgentRunRefusal::NoRunner(_) => StatusCode::CONFLICT,
        _ => StatusCode::UNPROCESSABLE_ENTITY,
    }
}

impl From<RunAgentError> for ApiError {
    fn from(error: RunAgentError) -> Self {
        match error {
            RunAgentError::Api(error) => error,
            RunAgentError::Refused(refusal) => ApiError::Coded {
                status: status_of(&refusal),
                code: refusal.code(),
                message: refusal.to_string(),
            },
        }
    }
}

impl IntoResponse for RunAgentError {
    fn into_response(self) -> Response {
        match self {
            Self::Api(error) => error.into_response(),
            Self::Refused(refusal) => {
                let status = status_of(&refusal);
                let body = ApiErrorResponse {
                    code: refusal.code(),
                    status: status.as_u16(),
                    message: refusal.to_string(),
                };
                (status, Json(body)).into_response()
            }
        }
    }
}

/// The run model the caller asked for, refused before anything is stored
/// when no connected provider serves it.
pub(crate) async fn checked_model(
    state: &AppState,
    caller: &Caller,
    model: Option<String>,
) -> Result<Option<String>, RunAgentError> {
    let Some(model) = model else {
        return Ok(None);
    };
    let checked = state
        .usecase
        .check_run_model(caller.subject(), &model)
        .await??;
    Ok(Some(checked.as_str().to_owned()))
}

#[utoipa::path(
    post,
    path = "/api/v1/cards/{card_id}/agent-runs",
    operation_id = "runCardAgent",
    tag = super::TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    request_body = RunAgentRequest,
    responses(
        (status = 202, description = "A run of the card's assignee agent is queued: with its connectors, or with `repository` an Execute run in the sandboxed executor (audit when writes are not allowed, change otherwise)", body = RunAgentResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused (an agent cannot start an agent run; `allow_writes` is refused for an agent whose autonomy ceiling is `ask` or `read_only`), or repository_not_allowed: the GitHub installation does not reach that repository", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "not_connected (the message names the connector slug), agent_identity_not_active (the agent's FerrisKey client is not ready yet), no_provider (neither the caller nor the organization connected an LLM provider; with `repository`, one of the provider of the harness the agent's model runs on, Anthropic when no harness takes it), github_not_connected, executor_disabled, budget_spent (the monthly budget of the organization or of the agent is spent), execution_already_active, or the card changed since it was read", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "model_not_available (no harness with a connected provider serves `model`), card_without_agent, agent_archived, agent_paused, agent_read_only (an approved call or plan does not run for an agent capped to read-only), repository_not_granted (the agent may not work on that repository), too_many_repositories (more than 4 `extra_repositories`, a duplicate, or the primary repository among them), or an invalid repository, extra repository or base_branch", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    RunAgentPath { card_id }: RunAgentPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Extension(CodeHostHandle(github)): Extension<CodeHostHandle>,
    runner: Option<Extension<RunnerHandle>>,
    Json(request): Json<RunAgentRequest>,
) -> Result<(StatusCode, Json<RunAgentResponse>), RunAgentError> {
    let runner = runner.map(|Extension(runner)| runner);
    let mut command = StartAgentRun {
        expected_version: request.expected_version,
        allow_writes: request.allow_writes,
        model: checked_model(&state, &caller, request.model).await?,
    };
    let started = match request.repository {
        None => start_with_connectors(&state, &caller, card_id, command).await?,
        Some(repository) if delegates(&state, &caller, card_id).await? => {
            let mut repositories = vec![repository.parse::<RepositoryRef>()?.to_string()];
            for extra in &request.extra_repositories {
                repositories.push(extra.parse::<RepositoryRef>()?.to_string());
            }
            let mut edit = EditCard::new(command.expected_version);
            edit.repositories = Change::Set(repositories);
            command.expected_version = state
                .usecase
                .edit_card(caller.subject(), card_id, edit)
                .await?
                .version;
            start_with_connectors(&state, &caller, card_id, command).await?
        }
        Some(repository) => {
            let target = with_extra_repositories(
                RepositoryTarget::new(repository.parse()?, request.base_branch)?,
                &request.extra_repositories,
            )?;
            start_on_repository(
                &state,
                &github,
                runner.as_ref(),
                caller.subject(),
                card_id,
                command,
                target,
            )
            .await?
        }
    };
    Ok((
        StatusCode::ACCEPTED,
        Json(RunAgentResponse {
            run_id: started.run_id,
            model: started.model,
        }),
    ))
}

/// A delegating agent runs in the agent loop, the only place it can call
/// `delegate_task`: the executor holds no token. The repositories it was given
/// become those of the task, which its subtasks draw from.
async fn delegates(
    state: &AppState,
    caller: &Caller,
    card_id: CardId,
) -> Result<bool, RunAgentError> {
    let card = state
        .usecase
        .card_detail(caller.subject(), card_id)
        .await?
        .card;
    let Some(agent_id) = card.attributes.assignee_agent_id else {
        return Ok(false);
    };
    Ok(state
        .usecase
        .get_crew_agent(caller.subject(), agent_id)
        .await?
        .can_delegate())
}

/// Starts the agent with its connectors. When the API exchanges tokens, the
/// caller's token goes to the agent's own client, for the run to act for them.
pub(crate) async fn start_with_connectors(
    state: &AppState,
    caller: &Caller,
    card_id: CardId,
    command: StartAgentRun,
) -> Result<matos_core::StartedAgentRun, AgentRunError> {
    match &state.delegation {
        Some(delegation) => {
            state
                .usecase
                .start_agent_run_delegated(
                    caller.subject(),
                    card_id,
                    command,
                    RunDelegation {
                        exchanger: &delegation.exchanger,
                        issuer: &caller.organization.issuer_url,
                        user_token: &caller.token,
                    },
                )
                .await
        }
        None => {
            state
                .usecase
                .start_agent_run(caller.subject(), card_id, command)
                .await
        }
    }
}

/// Refuses what the agent and the organization lack before it asks GitHub
/// whether the installation reaches the repository and which branch to use.
/// With runners, the work goes to a runner instead, as a turn of the card's
/// session for its agent.
pub(crate) async fn start_on_repository(
    state: &AppState,
    github: &GithubApps,
    runner: Option<&RunnerHandle>,
    subject: Subject,
    card_id: CardId,
    command: StartAgentRun,
    mut target: RepositoryTarget,
) -> Result<matos_core::StartedAgentRun, RunAgentError> {
    if let Some(runner) = runner {
        return start_on_runner(state, runner, subject, card_id, command, target).await;
    }
    state
        .usecase
        .check_agent_repository_run(subject.clone(), card_id, command.clone(), &target)
        .await?;
    let organization_id = subject.organization_id;
    let not_connected = || RunAgentError::Refused(AgentRunRefusal::GithubNotConnected);
    if github.client(organization_id).await?.is_none() {
        return Err(not_connected());
    }
    let installation = state
        .usecase
        .github_installation(subject.clone())
        .await?
        .ok_or_else(not_connected)?;
    let reachable = github
        .repositories(organization_id, installation.installation_id)
        .await?;
    for repository in
        std::iter::once(&target.repository).chain(target.extra_repositories.as_slice())
    {
        if !reaches(&reachable, repository) {
            return Err(RunAgentError::Api(ApiError::Forbidden(Some(
                "repository_not_allowed".into(),
            ))));
        }
    }
    if target.base_branch.is_none() {
        target.base_branch = Some(
            github
                .default_branch(
                    organization_id,
                    installation.installation_id,
                    &target.repository,
                )
                .await?,
        );
    }
    Ok(state
        .usecase
        .start_agent_repository_run(subject, card_id, command, target)
        .await?)
}

/// Queues the turn, then sends it to its runner once the run is stored. A
/// turn that cannot be sent fails at once rather than wait for the
/// liveness check.
async fn start_on_runner(
    state: &AppState,
    RunnerHandle(runners): &RunnerHandle,
    subject: Subject,
    card_id: CardId,
    command: StartAgentRun,
    target: RepositoryTarget,
) -> Result<matos_core::StartedAgentRun, RunAgentError> {
    let organization_id = subject.organization_id;
    let queued = state
        .usecase
        .start_runner_turn(subject, card_id, command, target, &runners.settings)
        .await?;
    let model = queued.turn.model.clone();
    if let Err(error) = runners.jobs.send(Job::TurnStart(queued.turn)).await {
        tracing::error!(run_id = %queued.run_id, %error, "the turn did not reach its runner");
        let unsent = StaleTurn {
            run_id: queued.run_id,
            organization_id,
            reason: UNSENT_REASON.to_owned(),
        };
        if let Err(error) = state.usecase.fail_runner_turn(&unsent).await {
            tracing::warn!(run_id = %queued.run_id, %error, "failing the unsent turn failed");
        }
        return Err(RunAgentError::Api(ApiError::Busy(UNSENT_REASON.to_owned())));
    }
    Ok(matos_core::StartedAgentRun {
        run_id: queued.run_id,
        model,
    })
}

const UNSENT_REASON: &str = "matos n'a pas pu envoyer le tour au runner : Iggy est-il joignable ?";

/// GitHub names are case-insensitive.
fn reaches(reachable: &[RepositoryRef], repository: &RepositoryRef) -> bool {
    reachable.iter().any(|candidate| {
        candidate.owner().eq_ignore_ascii_case(repository.owner())
            && candidate.name().eq_ignore_ascii_case(repository.name())
    })
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use matos_core::domain::agent_task::model_choice::ChoiceRefusal;

    use super::*;

    async fn rendered(error: impl Into<RunAgentError>) -> (StatusCode, serde_json::Value) {
        let response = error.into().into_response();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    #[tokio::test]
    async fn refusals_are_422_except_a_missing_connection_which_is_a_409_naming_the_slug() {
        let cases = [
            (
                AgentRunRefusal::NoAssignee,
                StatusCode::UNPROCESSABLE_ENTITY,
                "card_without_agent",
            ),
            (
                AgentRunRefusal::AgentArchived,
                StatusCode::UNPROCESSABLE_ENTITY,
                "agent_archived",
            ),
            (
                AgentRunRefusal::AgentPaused,
                StatusCode::UNPROCESSABLE_ENTITY,
                "agent_paused",
            ),
            (
                AgentRunRefusal::NotConnected("mestier".into()),
                StatusCode::CONFLICT,
                "not_connected",
            ),
            (
                AgentRunRefusal::NoProvider,
                StatusCode::CONFLICT,
                "no_provider",
            ),
            (
                AgentRunRefusal::RepositoryNotGranted("acme/web".into()),
                StatusCode::UNPROCESSABLE_ENTITY,
                "repository_not_granted",
            ),
            (
                AgentRunRefusal::GithubNotConnected,
                StatusCode::CONFLICT,
                "github_not_connected",
            ),
            (
                AgentRunRefusal::ExecutorDisabled("EXECUTOR_NAMESPACE".into()),
                StatusCode::CONFLICT,
                "executor_disabled",
            ),
            (
                AgentRunRefusal::NoRunner("aucun runner n'est en ligne".into()),
                StatusCode::CONFLICT,
                "no_runner",
            ),
            (
                AgentRunRefusal::HarnessNotSupported("devstral".into()),
                StatusCode::UNPROCESSABLE_ENTITY,
                "harness_not_supported",
            ),
            (
                AgentRunRefusal::BudgetSpent("l'organisation".into()),
                StatusCode::CONFLICT,
                "budget_spent",
            ),
            (
                AgentRunRefusal::ProviderNotUsable(ChoiceRefusal::Private),
                StatusCode::CONFLICT,
                "provider_not_usable",
            ),
            (
                AgentRunRefusal::ModelNotAvailable("gpt-6.1-sol".into()),
                StatusCode::UNPROCESSABLE_ENTITY,
                "model_not_available",
            ),
        ];
        for (refusal, expected, code) in cases {
            let message = refusal.to_string();
            let (status, body) = rendered(AgentRunError::Refused(refusal)).await;
            assert_eq!(status, expected);
            assert_eq!(body["code"], code);
            assert_eq!(body["message"], message);
        }
    }

    #[tokio::test]
    async fn a_core_error_keeps_its_usual_mapping() {
        let (status, body) = rendered(CoreError::NotFound).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "not_found");
    }

    #[test]
    fn writes_are_off_unless_asked() {
        let request: RunAgentRequest =
            serde_json::from_value(serde_json::json!({"expected_version": 2})).unwrap();
        assert!(!request.allow_writes);
        assert_eq!(request.repository, None);
        assert_eq!(request.base_branch, None);
        assert!(request.extra_repositories.is_empty());
    }

    #[test]
    fn extra_repositories_are_parsed_and_bounded() {
        let target = || RepositoryTarget::new("acme/web".parse().unwrap(), None).unwrap();
        let names = |names: &[&str]| {
            names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>()
        };
        let kept = with_extra_repositories(target(), &names(&["acme/api", "acme/docs"])).unwrap();
        assert_eq!(kept.extra_repositories.as_slice().len(), 2);
        for refused in [
            names(&["acme/a", "acme/b", "acme/c", "acme/d", "acme/e"]),
            names(&["acme/api", "acme/api"]),
            names(&["acme/web"]),
        ] {
            assert!(matches!(
                with_extra_repositories(target(), &refused),
                Err(RunAgentError::Refused(AgentRunRefusal::TooManyRepositories))
            ));
        }
        assert!(matches!(
            with_extra_repositories(target(), &names(&["not a repository"])),
            Err(RunAgentError::Api(_))
        ));
    }

    #[tokio::test]
    async fn too_many_repositories_is_a_422_with_its_code() {
        let (status, body) =
            rendered(AgentRunError::Refused(AgentRunRefusal::TooManyRepositories)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body["code"], "too_many_repositories");
    }

    #[test]
    fn the_reachable_check_ignores_case() {
        let reachable: Vec<RepositoryRef> = vec!["Acme/Web".parse().unwrap()];
        assert!(reaches(&reachable, &"acme/web".parse().unwrap()));
        assert!(!reaches(&reachable, &"acme/api".parse().unwrap()));
    }
}
