use matos_common::{AgentId, CardId, CoreError};
use matos_macros::transactional;

use super::{MatosUseCase, agent_run::delegating_parents};
use crate::domain::{
    agent_task::{
        delegated_access::Delegator,
        subtask::{SubtaskRefusal, SubtaskRequest, parse_repositories, vet_subtask},
    },
    authorization::Subject,
    card::{
        Card,
        attributes::{Attributes, Repositories},
        ports::CardRepository,
        service::{CardService, CreateCard},
    },
    crew::ports::CrewRepository,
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

    /// Creates a subtask of `parent` for one of `delegator`'s direct reports.
    /// `subject` is the person who started the delegator's run, with the
    /// delegator as actor. The repositories are the only access the subtask
    /// gets, and only those of the parent task the delegator holds.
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
        if let Some(spent) = self.spent_budget_of(&tx, target).await? {
            let holder = match spent.budget.agent_id {
                None => "the organization".to_owned(),
                Some(_) => target.slug.as_str().to_owned(),
            };
            return Ok(Err(SubtaskRefusal::BudgetSpent(holder)));
        }
        let card = CardService::new(
            card_repository,
            card_comment_repository,
            transcript_repository,
            emitter,
            authz,
        )
        .delegate(
            subject,
            parent.id,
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
        Ok(Ok(card))
    }
}
