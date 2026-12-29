use matos_common::{AgentId, CoreError, OrganizationId};

use super::AgentMemoryRecord;

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait AgentMemoryRepository: Send {
    fn find(
        &mut self,
        organization_id: OrganizationId,
        agent_id: AgentId,
    ) -> impl Future<Output = Result<Option<AgentMemoryRecord>, CoreError>> + Send;

    /// As `find`, and holds the agent until the transaction ends, so the
    /// appends of concurrent runs do not overwrite one another.
    fn find_for_update(
        &mut self,
        organization_id: OrganizationId,
        agent_id: AgentId,
    ) -> impl Future<Output = Result<Option<AgentMemoryRecord>, CoreError>> + Send;

    fn upsert(
        &mut self,
        memory: &AgentMemoryRecord,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}
