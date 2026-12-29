use matos_common::{AgentId, CoreError, OrganizationId, RunId};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::domain::{
    agent_memory::{
        AgentMemoryRecord, Remembered,
        service::{AgentMemoryService, remember},
    },
    authorization::Subject,
};

impl MatosUseCase {
    /// `None` while nobody wrote to the agent's memory.
    #[transactional(agent_memory, crew_agent, authz)]
    pub async fn agent_memory(
        &self,
        subject: Subject,
        agent_id: AgentId,
    ) -> Result<Option<AgentMemoryRecord>, CoreError> {
        AgentMemoryService::new(agent_memory_repository, crew_agent_repository, authz)
            .get(subject, agent_id)
            .await
    }

    #[transactional(agent_memory, crew_agent, authz)]
    pub async fn replace_agent_memory(
        &self,
        subject: Subject,
        agent_id: AgentId,
        content: String,
    ) -> Result<AgentMemoryRecord, CoreError> {
        AgentMemoryService::new(agent_memory_repository, crew_agent_repository, authz)
            .replace(subject, agent_id, content)
            .await
    }

    /// Adds the facts an execution proposed to its agent's memory.
    #[transactional(agent_memory)]
    pub async fn remember_agent_facts(
        &self,
        organization_id: OrganizationId,
        agent_id: AgentId,
        run_id: RunId,
        facts: &[&str],
    ) -> Result<Remembered, CoreError> {
        let mut agent_memory_repository = agent_memory_repository;
        remember(
            &mut agent_memory_repository,
            organization_id,
            agent_id,
            run_id,
            facts,
        )
        .await
    }
}
