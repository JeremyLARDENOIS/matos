use chrono::{SubsecRound, Utc};
use matos_common::{AgentId, CoreError, OrganizationId, RunId};

use super::{
    AgentMemory, AgentMemoryRecord, Learned, Remembered, ports::AgentMemoryRepository, run_author,
};
use crate::domain::{
    authorization::{AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require},
    crew::ports::CrewRepository,
};

pub struct AgentMemoryService<'a, M, C, A> {
    memories: M,
    agents: C,
    authorizer: &'a A,
}

impl<'a, M, C, A> AgentMemoryService<'a, M, C, A>
where
    M: AgentMemoryRepository,
    C: CrewRepository,
    A: Authorizer,
{
    pub fn new(memories: M, agents: C, authorizer: &'a A) -> Self {
        Self {
            memories,
            agents,
            authorizer,
        }
    }

    /// `None` while nobody wrote to the memory.
    pub async fn get(
        mut self,
        subject: Subject,
        agent_id: AgentId,
    ) -> Result<Option<AgentMemoryRecord>, CoreError> {
        let organization_id = subject.organization_id;
        self.require(subject, Action::AgentRead, agent_id).await?;
        self.agents
            .find(organization_id, agent_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        self.memories.find(organization_id, agent_id).await
    }

    /// Replaces the whole memory; refused to agents, and when a line looks
    /// like a secret.
    pub async fn replace(
        mut self,
        subject: Subject,
        agent_id: AgentId,
        content: String,
    ) -> Result<AgentMemoryRecord, CoreError> {
        if subject.actor.is_some() {
            return Err(CoreError::Forbidden {
                reason: Some("agents may not edit a memory".into()),
            });
        }
        let organization_id = subject.organization_id;
        let author = subject.id.clone();
        self.require(subject, Action::AgentManage, agent_id).await?;
        self.agents
            .find(organization_id, agent_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        let content = AgentMemory::try_from(content)?;
        if content.secret_line().is_some() {
            return Err(CoreError::Invalid(
                "a line of the memory looks like a secret".into(),
            ));
        }
        let record = AgentMemoryRecord {
            agent_id,
            organization_id,
            content,
            updated_by: author,
            updated_at: Utc::now().trunc_subsecs(6),
        };
        self.memories.upsert(&record).await?;
        Ok(record)
    }

    async fn require(
        &self,
        subject: Subject,
        action: Action,
        agent_id: AgentId,
    ) -> Result<(), CoreError> {
        require(
            self.authorizer,
            AccessRequest::new(subject, action, ResourceKind::Agent, Some(agent_id.0)),
        )
        .await
    }
}

/// Adds the facts a run proposed to its agent's memory, in the name of the
/// run; nothing is written when none is kept.
pub async fn remember<M: AgentMemoryRepository>(
    memories: &mut M,
    organization_id: OrganizationId,
    agent_id: AgentId,
    run_id: RunId,
    proposals: &[&str],
) -> Result<Remembered, CoreError> {
    let Learned {
        memory,
        added,
        dropped,
    } = memories
        .find_for_update(organization_id, agent_id)
        .await?
        .map(|record| record.content)
        .unwrap_or_default()
        .learn(proposals);
    if added > 0 {
        memories
            .upsert(&AgentMemoryRecord {
                agent_id,
                organization_id,
                content: memory,
                updated_by: run_author(run_id),
                updated_at: Utc::now().trunc_subsecs(6),
            })
            .await?;
    }
    Ok(Remembered { added, dropped })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::domain::{
        agent_memory::{LEARNED_HEADING, ports::MockAgentMemoryRepository},
        authorization::{Decision, ports::MockAuthorizer},
        crew::{ports::MockCrewRepository, tests::agent},
    };

    fn member(organization_id: OrganizationId) -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id,
            actor: None,
            is_admin: false,
        }
    }

    fn deciding(decision: Decision, expected: Action) -> MockAuthorizer {
        let mut authorizer = MockAuthorizer::new();
        authorizer.expect_evaluate().returning(move |request| {
            assert_eq!(request.action, expected);
            assert_eq!(request.resource.kind, ResourceKind::Agent);
            let decision = decision.clone();
            Box::pin(async move { Ok(decision) })
        });
        authorizer
    }

    fn holding_agent(organization_id: OrganizationId) -> (MockCrewRepository, AgentId) {
        let found = agent(organization_id, "dev");
        let id = found.id;
        let mut agents = MockCrewRepository::new();
        agents.expect_find().returning(move |_, _| {
            let found = found.clone();
            Box::pin(async move { Ok(Some(found)) })
        });
        (agents, id)
    }

    fn record(
        organization_id: OrganizationId,
        agent_id: AgentId,
        content: &str,
    ) -> AgentMemoryRecord {
        AgentMemoryRecord {
            agent_id,
            organization_id,
            content: AgentMemory::try_from(content.to_owned()).unwrap(),
            updated_by: "user-0".into(),
            updated_at: Utc::now().trunc_subsecs(6),
        }
    }

    fn storing(
        current: Option<AgentMemoryRecord>,
    ) -> (
        MockAgentMemoryRepository,
        Arc<Mutex<Vec<AgentMemoryRecord>>>,
    ) {
        let saved = Arc::new(Mutex::new(Vec::new()));
        let mut memories = MockAgentMemoryRepository::new();
        let found = current.clone();
        memories.expect_find().returning(move |_, _| {
            let found = found.clone();
            Box::pin(async move { Ok(found) })
        });
        memories.expect_find_for_update().returning(move |_, _| {
            let found = current.clone();
            Box::pin(async move { Ok(found) })
        });
        let sink = saved.clone();
        memories.expect_upsert().returning(move |record| {
            sink.lock().unwrap().push(record.clone());
            Box::pin(async { Ok(()) })
        });
        (memories, saved)
    }

    #[tokio::test]
    async fn a_reader_of_the_agent_reads_its_memory() {
        let organization_id = OrganizationId::new();
        let (agents, agent_id) = holding_agent(organization_id);
        let (memories, _) = storing(Some(record(organization_id, agent_id, "- a")));
        let authorizer = deciding(Decision::Allow, Action::AgentRead);

        let found = AgentMemoryService::new(memories, agents, &authorizer)
            .get(member(organization_id), agent_id)
            .await
            .unwrap()
            .unwrap();

        assert_eq!(found.content.as_str(), "- a");
    }

    #[tokio::test]
    async fn the_memory_of_an_unknown_agent_is_not_found() {
        let organization_id = OrganizationId::new();
        let mut agents = MockCrewRepository::new();
        agents
            .expect_find()
            .returning(|_, _| Box::pin(async { Ok(None) }));
        let authorizer = deciding(Decision::Allow, Action::AgentRead);

        let error = AgentMemoryService::new(MockAgentMemoryRepository::new(), agents, &authorizer)
            .get(member(organization_id), AgentId::new())
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::NotFound));
    }

    #[tokio::test]
    async fn whoever_may_manage_the_agent_replaces_its_memory() {
        let organization_id = OrganizationId::new();
        let (agents, agent_id) = holding_agent(organization_id);
        let (memories, saved) = storing(None);
        let authorizer = deciding(Decision::Allow, Action::AgentManage);

        let replaced = AgentMemoryService::new(memories, agents, &authorizer)
            .replace(member(organization_id), agent_id, "# Notes\n- a".into())
            .await
            .unwrap();

        assert_eq!(replaced.updated_by, "user-1");
        assert_eq!(saved.lock().unwrap().as_slice(), [replaced]);
    }

    #[tokio::test]
    async fn the_policy_and_agents_are_refused_the_edit() {
        let organization_id = OrganizationId::new();
        let denied = deciding(
            Decision::Deny {
                reason: "no".into(),
            },
            Action::AgentManage,
        );
        let error = AgentMemoryService::new(
            MockAgentMemoryRepository::new(),
            MockCrewRepository::new(),
            &denied,
        )
        .replace(member(organization_id), AgentId::new(), "a".into())
        .await
        .unwrap_err();
        assert!(matches!(error, CoreError::Forbidden { .. }));

        let mut agent_subject = member(organization_id);
        agent_subject.actor = Some("agent-dev".into());
        let error = AgentMemoryService::new(
            MockAgentMemoryRepository::new(),
            MockCrewRepository::new(),
            &MockAuthorizer::new(),
        )
        .replace(agent_subject, AgentId::new(), "a".into())
        .await
        .unwrap_err();
        assert!(matches!(error, CoreError::Forbidden { .. }));
    }

    #[tokio::test]
    async fn a_memory_too_long_or_holding_a_secret_is_refused() {
        let organization_id = OrganizationId::new();
        for content in ["a".repeat(8001), "- a\n- password: x".to_owned()] {
            let (agents, agent_id) = holding_agent(organization_id);
            let authorizer = deciding(Decision::Allow, Action::AgentManage);
            let error =
                AgentMemoryService::new(MockAgentMemoryRepository::new(), agents, &authorizer)
                    .replace(member(organization_id), agent_id, content)
                    .await
                    .unwrap_err();
            assert!(matches!(error, CoreError::Invalid(_)), "{error}");
        }
    }

    #[tokio::test]
    async fn a_run_adds_its_facts_in_its_own_name() {
        let organization_id = OrganizationId::new();
        let agent_id = AgentId::new();
        let run_id = RunId::new();
        let (mut memories, saved) =
            storing(Some(record(organization_id, agent_id, "Notes du membre")));

        let learned = remember(
            &mut memories,
            organization_id,
            agent_id,
            run_id,
            &["Tests : `make test`", "token ghp_abc"],
        )
        .await
        .unwrap();

        assert_eq!(
            learned,
            Remembered {
                added: 1,
                dropped: 1
            }
        );
        let saved = saved.lock().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].updated_by, format!("agent:{run_id}"));
        assert_eq!(
            saved[0].content.as_str(),
            format!("Notes du membre\n\n{LEARNED_HEADING}\n- Tests : `make test`")
        );
    }

    #[tokio::test]
    async fn a_run_without_a_kept_fact_writes_nothing() {
        let organization_id = OrganizationId::new();
        let (mut memories, saved) = storing(None);

        let learned = remember(
            &mut memories,
            organization_id,
            AgentId::new(),
            RunId::new(),
            &["password=x", "  "],
        )
        .await
        .unwrap();

        assert_eq!(
            learned,
            Remembered {
                added: 0,
                dropped: 2
            }
        );
        assert!(saved.lock().unwrap().is_empty());
    }
}
