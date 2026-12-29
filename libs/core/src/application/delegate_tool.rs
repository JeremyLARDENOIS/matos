use matos_common::{CoreError, OrganizationId, RunId};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{DelegateSubtask, MatosUseCase, agent_run::AgentTaskSource};
use crate::domain::{
    agent_task::{ExtraRepositories, RepositoryTarget, StartAgentRun, actor_of},
    authorization::Subject,
    conversation::turn::ToolSpec,
    crew::CrewAgent,
    execution::{RepositoryRef, ports::CodeHost},
    integration::intervention::ToolAnswer,
    run::Run,
};

pub(super) const DELEGATE_TOOL: &str = "delegate_task";

const INTERNAL: &str = "internal error, the subtask was not created";

#[derive(Debug, Deserialize)]
struct DelegateArguments {
    agent: String,
    title: String,
    description: String,
    #[serde(default)]
    repositories: Vec<String>,
}

pub(super) fn delegate_spec() -> ToolSpec {
    ToolSpec {
        name: DELEGATE_TOOL.to_owned(),
        description: "Hands a piece of this task to one of your direct reports as a subtask and starts it. The agent sees only what you write here and the repositories you list. Give it access to a repository only if its role needs it.".to_owned(),
        parameters: json!({
            "type": "object",
            "properties": {
                "agent": {
                    "type": "string",
                    "description": "The slug of one of your direct reports."
                },
                "title": {
                    "type": "string",
                    "description": "A short title for the subtask."
                },
                "description": {
                    "type": "string",
                    "description": "What to do, with everything the agent needs to do it."
                },
                "repositories": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "owner/name of the repositories to give the agent access to, only those its role needs, among the repositories of this task that you hold. Leave empty when it needs none."
                }
            },
            "required": ["agent", "title", "description"]
        }),
    }
}

pub(super) fn team_prompt(reports: &[CrewAgent]) -> String {
    let team = reports
        .iter()
        .map(|agent| {
            format!(
                "- {} ({}) : {}",
                agent.slug.as_str(),
                agent.role,
                agent.description
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "Tu peux déléguer avec l'outil {DELEGATE_TOOL}. Ton équipe directe :\n{team}\n\
         Donne à un sous-agent l'accès à un dépôt seulement si son rôle l'exige, et uniquement parmi les dépôts de cette tâche que tu détiens. Un sous-agent ne voit que ce que tu écris dans la description de la sous-tâche. Il travaille seul : ne l'attends pas, dis dans ta réponse ce que tu as délégué."
    )
}

fn refused(text: impl Into<String>, summary: &str) -> ToolAnswer {
    ToolAnswer {
        succeeded: false,
        text: text.into(),
        summary: summary.to_owned(),
    }
}

impl MatosUseCase {
    pub(super) async fn delegate_from_run<H: CodeHost>(
        &self,
        host: Option<&H>,
        run: &Run,
        source: &AgentTaskSource,
        arguments: &Value,
    ) -> ToolAnswer {
        let arguments: DelegateArguments = match serde_json::from_value(arguments.clone()) {
            Ok(arguments) => arguments,
            Err(error) => {
                return refused(
                    format!("Invalid arguments: {error}. Fix the call once."),
                    "delegate_task: invalid arguments",
                );
            }
        };
        let delegating = Subject {
            id: run.initiated_by.clone(),
            organization_id: run.organization_id,
            actor: Some(actor_of(source.agent.slug.as_str())),
            is_admin: false,
        };
        let created = self
            .delegate_subtask(
                delegating.clone(),
                source.agent.id,
                source.task.card_id,
                DelegateSubtask {
                    title: arguments.title,
                    description: arguments.description,
                    agent_slug: arguments.agent.clone(),
                    repositories: arguments.repositories.clone(),
                },
            )
            .await;
        let card = match created {
            Ok(Ok(card)) => card,
            Ok(Err(refusal)) => {
                return refused(
                    format!("Refused: {refusal}. Do not retry unless you change what is wrong."),
                    "delegate_task: refused",
                );
            }
            Err(CoreError::Invalid(message)) => {
                return refused(format!("Refused: {message}."), "delegate_task: invalid");
            }
            Err(error) => {
                tracing::warn!(run_id = %run.id, %error, "the subtask was not created");
                return refused(INTERNAL, "delegate_task: internal error");
            }
        };
        let command = StartAgentRun {
            expected_version: card.version,
            allow_writes: source.task.allow_writes,
            model: None,
        };
        let started = if arguments.repositories.is_empty() {
            self.start_subtask_run(delegating, card.id, command)
                .await
                .map(|started| started.run_id)
                .map_err(|error| error.to_string())
        } else {
            self.start_on_repositories(host, delegating, card.id, command, &arguments.repositories)
                .await
        };
        match started {
            Ok(run_id) => ToolAnswer {
                succeeded: true,
                text: format!(
                    "Subtask {} was created for {} and started (run {run_id}). It runs on its own: do not wait for it, say in your answer what you delegated.",
                    card.id, arguments.agent
                ),
                summary: format!("delegate_task: {} started", arguments.agent),
            },
            Err(reason) => refused(
                format!(
                    "Subtask {} was created for {} but could not be started: {reason}. Do not create it again; say in your answer that a person must start it.",
                    card.id, arguments.agent
                ),
                "delegate_task: created, not started",
            ),
        }
    }

    async fn start_on_repositories<H: CodeHost>(
        &self,
        host: Option<&H>,
        delegating: Subject,
        card_id: matos_common::CardId,
        command: StartAgentRun,
        names: &[String],
    ) -> Result<RunId, String> {
        let host = host.ok_or("les exécutions sur un dépôt ne sont pas disponibles")?;
        let organization_id = delegating.organization_id;
        let installation = self
            .github_installation_for(organization_id)
            .await
            .map_err(|error| error.to_string())?
            .ok_or("GitHub n'est pas connecté pour cette organisation")?;
        let mut parsed = names
            .iter()
            .map(|name| name.parse::<RepositoryRef>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| error.to_string())?
            .into_iter();
        let primary = parsed.next().ok_or("aucun dépôt")?;
        let extras = ExtraRepositories::new(&primary, parsed.collect())
            .map_err(|refusal| refusal.to_string())?;
        self.ensure_reachable(
            host,
            organization_id,
            installation.installation_id,
            &primary,
            &extras,
        )
        .await?;
        let base_branch = host
            .default_branch(organization_id, installation.installation_id, &primary)
            .await
            .map_err(|error| error.to_string())?;
        let target = RepositoryTarget {
            repository: primary,
            base_branch: Some(base_branch),
            extra_repositories: extras,
        };
        self.start_subtask_repository_run(delegating, card_id, command, target)
            .await
            .map(|started| started.run_id)
            .map_err(|error| error.to_string())
    }

    async fn ensure_reachable<H: CodeHost>(
        &self,
        host: &H,
        organization_id: OrganizationId,
        installation_id: i64,
        primary: &RepositoryRef,
        extras: &ExtraRepositories,
    ) -> Result<(), String> {
        let reachable = host
            .repositories(organization_id, installation_id)
            .await
            .map_err(|error| error.to_string())?;
        for repository in std::iter::once(primary).chain(extras.as_slice()) {
            let found = reachable.iter().any(|candidate| {
                candidate.owner().eq_ignore_ascii_case(repository.owner())
                    && candidate.name().eq_ignore_ascii_case(repository.name())
            });
            if !found {
                return Err(format!("l'installation GitHub n'atteint pas {repository}"));
            }
        }
        Ok(())
    }
}
