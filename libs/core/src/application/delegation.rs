use matos_common::{AgentId, CardId, CoreError};
use matos_macros::transactional;

use super::{MatosUseCase, agent_run::delegating_parents};
use crate::{
    domain::{
        agent_task::{
            delegated_access::Delegator,
            subtask::{SubtaskRefusal, SubtaskRequest, parse_repositories, vet_subtask},
        },
        authorization::Subject,
        card::{
            Card, Column,
            attributes::{Attributes, Repositories},
            ports::CardRepository,
            service::{CardService, CreateCard, MoveCard},
        },
        crew::ports::CrewRepository,
    },
    infrastructure::{
        card::postgres::{PgCardCommentRepository, PgCardRepository},
        transcript::postgres::PgTranscriptRepository,
    },
};

#[derive(Debug, Clone)]
pub struct DelegateSubtask {
    pub title: String,
    pub description: String,
    pub agent_slug: String,
    pub repositories: Vec<String>,
}

impl MatosUseCase {
    #[transactional(crew_agent)]
    pub(super) async fn direct_reports(
        &self,
        organization_id: matos_common::OrganizationId,
        agent: AgentId,
    ) -> Result<Vec<crate::domain::crew::CrewAgent>, CoreError> {
        let mut crew_agent_repository = crew_agent_repository;
        Ok(crew_agent_repository
            .list(organization_id, Some(false))
            .await?
            .into_iter()
            .filter(|candidate| candidate.reports_to == Some(agent) && !candidate.paused)
            .collect())
    }

    /// Creates a subtask of `parent` for one of `delegator`'s direct reports,
    /// on behalf of the person `subject` who started the delegator's run. The
    /// repositories are the only access the subtask gets, and only those of
    /// the parent task the delegator holds.
    #[transactional(card, card_comment, transcript, crew_agent, emitter, authz)]
    pub async fn delegate_subtask(
        &self,
        subject: Subject,
        delegator: AgentId,
        parent: CardId,
        command: DelegateSubtask,
    ) -> Result<Result<Card, SubtaskRefusal>, CoreError> {
        let mut card_repository = card_repository;
        let mut crew_agent_repository = crew_agent_repository;
        if subject.actor.is_some() {
            return Err(CoreError::Forbidden {
                reason: Some("a subtask is created for the person who started the run".into()),
            });
        }
        let organization_id = subject.organization_id;
        let parent = card_repository
            .find(organization_id, parent)
            .await?
            .ok_or(CoreError::NotFound)?;
        let delegator = crew_agent_repository
            .find(organization_id, delegator)
            .await?
            .ok_or(CoreError::NotFound)?;
        let team = crew_agent_repository
            .list(organization_id, Some(false))
            .await?;
        let target = team
            .iter()
            .find(|agent| agent.slug.as_str() == command.agent_slug);
        let repositories = parse_repositories(&command.repositories)?;
        let above = delegating_parents(&tx, organization_id, &parent).await?;
        let chain: Vec<Delegator<'_>> = above
            .iter()
            .map(|(card, agent)| Delegator { card, agent })
            .collect();
        let open_subtasks = card_repository
            .open_subtasks(organization_id, parent.id)
            .await?;
        let parent_depth = card_repository
            .ancestors(organization_id, parent.id)
            .await?
            .len();
        let request = SubtaskRequest {
            parent: &parent,
            delegator: &delegator,
            target,
            target_slug: &command.agent_slug,
            repositories: &repositories,
            parents_of_parent: &chain,
            parent_depth,
            open_subtasks,
        };
        if let Err(refusal) = vet_subtask(&request) {
            return Ok(Err(refusal));
        }
        let Some(target) = target else {
            return Ok(Err(SubtaskRefusal::UnknownAgent(command.agent_slug)));
        };
        let card = CardService::new(
            card_repository,
            card_comment_repository,
            transcript_repository,
            emitter,
            authz,
        )
        .create(
            subject.clone(),
            CreateCard {
                title: command.title,
                description: command.description,
                attributes: Attributes {
                    priority: parent.attributes.priority,
                    assignee_agent_id: Some(target.id),
                    parent_id: Some(parent.id),
                    repositories: Repositories::try_from(command.repositories)?,
                    ..Attributes::default()
                },
                ..CreateCard::default()
            },
        )
        .await?;
        let card = CardService::new(
            PgCardRepository::new(&tx),
            PgCardCommentRepository::new(&tx),
            PgTranscriptRepository::new(&tx),
            emitter,
            authz,
        )
        .move_card(
            subject,
            card.id,
            MoveCard {
                to: Column::Todo,
                expected_version: card.version,
                run_id: None,
            },
        )
        .await?;
        Ok(Ok(card))
    }
}
