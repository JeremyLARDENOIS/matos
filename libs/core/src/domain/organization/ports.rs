use matos_common::{AgentId, CoreError, OrganizationId};

use super::Organization;

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait OrganizationRepository: Send {
    fn find_by_issuer(
        &mut self,
        issuer_url: &str,
    ) -> impl Future<Output = Result<Option<Organization>, CoreError>> + Send;

    fn find(
        &mut self,
        id: OrganizationId,
    ) -> impl Future<Output = Result<Option<Organization>, CoreError>> + Send;

    /// The agent a new task starts with when its author picks none.
    fn default_agent(
        &mut self,
        id: OrganizationId,
    ) -> impl Future<Output = Result<Option<AgentId>, CoreError>> + Send;

    fn set_default_agent(
        &mut self,
        id: OrganizationId,
        agent: Option<AgentId>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn attachment_max_bytes(
        &mut self,
        id: OrganizationId,
    ) -> impl Future<Output = Result<u64, CoreError>> + Send;

    fn set_attachment_max_bytes(
        &mut self,
        id: OrganizationId,
        max_bytes: u64,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}
