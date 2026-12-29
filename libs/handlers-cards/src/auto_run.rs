//! Starts the card's agent when a person hands it work from the console:
//! creating a card for an agent, assigning one, or replying on its card.

use matos_common::{CardId, CoreError, RunId};
use matos_core::{
    StartedAgentRun,
    domain::{
        agent_task::{ExtraRepositories, MAX_EXTRA_REPOSITORIES, RepositoryTarget, StartAgentRun},
        card::Column,
        crew::CrewAgent,
        execution::RepositoryRef,
        run::{RunStatus, RunSubject},
    },
};
use matos_github::GithubApps;
use matos_handlers::{ApiError, AppState, Caller, RunnerHandle};
use serde::Serialize;
use utoipa::ToSchema;

use crate::run_agent::{RunAgentError, start_on_repository, start_with_connectors};

/// What handed the agent work.
pub enum Handoff {
    /// A new card; `repository` picks one when the agent has several.
    Created {
        repository: Option<RepositoryRef>,
        extra_repositories: Vec<RepositoryRef>,
        model: Option<String>,
    },
    Assigned,
    Replied,
}

/// Whether the agent started. One of `run_id` and `skipped` is set.
#[derive(Debug, Serialize, ToSchema)]
pub struct AgentRunOutcome {
    pub run_id: Option<RunId>,
    /// Why it did not: a refusal code of the agent-runs route (`no_provider`,
    /// `not_connected`…), `agent_busy` (a run is going; a reply posted now
    /// starts the next one when it ends), `cancel_forbidden` or
    /// `cancel_failed` (a reply asked to stop the run and it could not), or
    /// `failed`.
    pub skipped: Option<String>,
    /// French, for the person.
    pub message: Option<String>,
    /// The model chosen for the run; null when it runs on the agent's.
    pub model: Option<String>,
}

impl AgentRunOutcome {
    fn started(started: StartedAgentRun) -> Self {
        Self {
            run_id: Some(started.run_id),
            skipped: None,
            message: None,
            model: started.model,
        }
    }

    fn skipped(code: &str, message: impl Into<String>) -> Self {
        Self {
            run_id: None,
            skipped: Some(code.to_owned()),
            message: Some(message.into()),
            model: None,
        }
    }
}

pub async fn cancel_active_runs(
    state: &AppState,
    runner: Option<&RunnerHandle>,
    caller: &Caller,
    card_id: CardId,
) -> Result<(), AgentRunOutcome> {
    let subject = caller.subject();
    let detail = state
        .usecase
        .card_detail(subject.clone(), card_id)
        .await
        .map_err(|error| cancel_failure(card_id, &error))?;
    for overview in detail
        .runs
        .iter()
        .filter(|overview| matches!(overview.run.status, RunStatus::Queued | RunStatus::Running))
    {
        state
            .usecase
            .cancel_run(subject.clone(), overview.run.id)
            .await
            .map_err(|error| cancel_failure(card_id, &error))?;
        if let Some(RunnerHandle(runners)) = runner {
            runners
                .cancel(&state.usecase, subject.organization_id, overview.run.id)
                .await;
        }
    }
    Ok(())
}

fn cancel_failure(card_id: CardId, error: &CoreError) -> AgentRunOutcome {
    match error {
        CoreError::Forbidden { .. } => AgentRunOutcome::skipped(
            "cancel_forbidden",
            "Only the member who started the run or an admin can stop it: the message is posted, the agent is not restarted.",
        ),
        _ => {
            tracing::warn!(%card_id, ?error, "the active run was not cancelled");
            AgentRunOutcome::skipped(
                "cancel_failed",
                "The active run could not be stopped: the message is posted, the agent is not restarted.",
            )
        }
    }
}

enum Plan {
    Connectors,
    Repository(RepositoryTarget),
}

/// Starts the agent of `card_id` for the caller, writes off: each write asks
/// for an approval. `None` when there is no agent to start. Never fails the
/// request that handed the work: a refusal comes back as `skipped`.
pub async fn hand_off(
    state: &AppState,
    github: &GithubApps,
    runner: Option<&RunnerHandle>,
    caller: &Caller,
    card_id: CardId,
    handoff: Handoff,
) -> Option<AgentRunOutcome> {
    match try_hand_off(state, github, runner, caller, card_id, handoff).await {
        Ok(outcome) => outcome,
        Err(error) => {
            tracing::warn!(%card_id, ?error, "the agent was not started");
            Some(AgentRunOutcome::skipped(
                "failed",
                "The agent could not be started.",
            ))
        }
    }
}

async fn try_hand_off(
    state: &AppState,
    github: &GithubApps,
    runner: Option<&RunnerHandle>,
    caller: &Caller,
    card_id: CardId,
    handoff: Handoff,
) -> Result<Option<AgentRunOutcome>, CoreError> {
    let subject = caller.subject();
    let detail = state.usecase.card_detail(subject.clone(), card_id).await?;
    let card = detail.card;
    let Some(agent_id) = card.attributes.assignee_agent_id else {
        return Ok(None);
    };
    let open = match handoff {
        Handoff::Replied => !matches!(card.column, Column::Proposed | Column::Rejected),
        Handoff::Created { .. } | Handoff::Assigned => {
            matches!(card.column, Column::Todo | Column::InProgress)
        }
    };
    if !open {
        return Ok(None);
    }
    let model = match &handoff {
        Handoff::Created { model, .. } => model.clone(),
        Handoff::Assigned | Handoff::Replied => None,
    };
    let agent = state
        .usecase
        .get_crew_agent(subject.clone(), agent_id)
        .await?;
    if agent.can_delegate() {
        return Ok(Some(
            match start_with_connectors(
                state,
                caller,
                card_id,
                StartAgentRun {
                    expected_version: card.version,
                    allow_writes: false,
                    model,
                },
            )
            .await
            .map_err(RunAgentError::from)
            {
                Ok(started) => AgentRunOutcome::started(started),
                Err(error) => outcome_of(card_id, error),
            },
        ));
    }
    let previous = match handoff {
        Handoff::Replied => detail
            .runs
            .iter()
            .find_map(|overview| match &overview.run.subject {
                RunSubject::AgentTask { .. } => Some(Ok(Plan::Connectors)),
                RunSubject::Card {
                    repository,
                    extra_repositories,
                    ..
                } if !std::iter::once(repository)
                    .chain(extra_repositories)
                    .all(|used| agent.repository_grants.allows(used)) =>
                {
                    Some(plan_of(&agent, None, Vec::new()))
                }
                RunSubject::Card {
                    repository,
                    base_branch,
                    extra_repositories,
                    ..
                } => Some(
                    with_extras(
                        RepositoryTarget {
                            repository: repository.clone(),
                            base_branch: Some(base_branch.clone()),
                            extra_repositories: ExtraRepositories::default(),
                        },
                        extra_repositories.clone(),
                    )
                    .map(Plan::Repository),
                ),
                _ => None,
            }),
        _ => None,
    };
    let (requested, extras) = match handoff {
        Handoff::Created {
            repository,
            extra_repositories,
            ..
        } => (repository, extra_repositories),
        _ => (None, Vec::new()),
    };
    let chosen = card_repositories(card.attributes.repositories.as_slice());
    let (requested, extras, previous) = match chosen {
        Ok(Some((first, rest))) => (Some(first), rest, None),
        Ok(None) => (requested, extras, previous),
        Err(outcome) => return Ok(Some(outcome)),
    };
    let plan = match previous {
        Some(Ok(plan)) => plan,
        Some(Err(outcome)) => return Ok(Some(outcome)),
        None => match plan_of(&agent, requested, extras) {
            Ok(plan) => plan,
            Err(outcome) => return Ok(Some(outcome)),
        },
    };
    let command = StartAgentRun {
        expected_version: card.version,
        allow_writes: false,
        model,
    };
    let started = match plan {
        Plan::Connectors => start_with_connectors(state, caller, card_id, command)
            .await
            .map_err(RunAgentError::from),
        Plan::Repository(target) => {
            start_on_repository(state, github, runner, subject, card_id, command, target).await
        }
    };
    Ok(Some(match started {
        Ok(started) => AgentRunOutcome::started(started),
        Err(error) => outcome_of(card_id, error),
    }))
}

fn outcome_of(card_id: CardId, error: RunAgentError) -> AgentRunOutcome {
    match error {
        RunAgentError::Refused(refusal) => {
            AgentRunOutcome::skipped(refusal.code(), refusal.to_string())
        }
        RunAgentError::Api(ApiError::Conflict(_)) => AgentRunOutcome::skipped(
            "agent_busy",
            "The agent is already working on this task: it will read this message at the end of its turn.",
        ),
        RunAgentError::Api(error) => {
            tracing::warn!(%card_id, ?error, "the agent was not started");
            AgentRunOutcome::skipped("failed", "The agent could not be started.")
        }
    }
}

/// The repositories picked on the task: the first is where the agent works,
/// the others it modifies as well. `None` when the task names none.
#[allow(clippy::type_complexity)]
fn card_repositories(
    repositories: &[String],
) -> Result<Option<(RepositoryRef, Vec<RepositoryRef>)>, AgentRunOutcome> {
    let mut parsed = repositories
        .iter()
        .map(|name| name.parse::<RepositoryRef>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| AgentRunOutcome::skipped("failed", "A repository of the task is invalid."))?
        .into_iter();
    Ok(parsed.next().map(|first| (first, parsed.collect())))
}

/// Where the agent works when nothing says otherwise: its connectors, or the
/// repositories it is granted, the first being its primary one. Past what one
/// run modifies, none: the person names them.
fn plan_of(
    agent: &CrewAgent,
    requested: Option<RepositoryRef>,
    extras: Vec<RepositoryRef>,
) -> Result<Plan, AgentRunOutcome> {
    let repositories = agent.repository_grants.as_slice();
    if let Some(repository) = requested {
        return with_extras(
            RepositoryTarget {
                repository,
                base_branch: None,
                extra_repositories: ExtraRepositories::default(),
            },
            extras,
        )
        .map(Plan::Repository);
    }
    if !agent.connector_grants.as_slice().is_empty() || repositories.is_empty() {
        return Ok(Plan::Connectors);
    }
    match repositories {
        [primary, granted @ ..] if granted.len() <= MAX_EXTRA_REPOSITORIES => with_extras(
            RepositoryTarget {
                repository: primary.clone(),
                base_branch: None,
                extra_repositories: ExtraRepositories::default(),
            },
            if granted.is_empty() {
                extras
            } else {
                granted.to_vec()
            },
        )
        .map(Plan::Repository),
        _ => Ok(Plan::Connectors),
    }
}

fn with_extras(
    mut target: RepositoryTarget,
    extras: Vec<RepositoryRef>,
) -> Result<RepositoryTarget, AgentRunOutcome> {
    target.extra_repositories = ExtraRepositories::new(&target.repository, extras)
        .map_err(|refusal| AgentRunOutcome::skipped(refusal.code(), refusal.to_string()))?;
    Ok(target)
}
