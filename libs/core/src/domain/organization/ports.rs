use matos_common::{AgentId, CoreError, OrganizationId};

use super::{Organization, OrganizationSlug, currency::OrganizationCurrency};

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait OrganizationRepository: Send {
    fn find_by_issuer(
        &mut self,
        issuer_url: &str,
    ) -> impl Future<Output = Result<Option<Organization>, CoreError>> + Send;

    /// The issuer URLs of every organization, or of the one with `slug`.
    fn issuers(
        &mut self,
        slug: Option<OrganizationSlug>,
    ) -> impl Future<Output = Result<Vec<String>, CoreError>> + Send;

    /// The organization of `issuer_url`, created with `slug` and `name` when
    /// none exists yet. An existing one is returned unchanged.
    fn ensure(
        &mut self,
        slug: &OrganizationSlug,
        name: &str,
        issuer_url: &str,
    ) -> impl Future<Output = Result<Organization, CoreError>> + Send;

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

    fn currency(
        &mut self,
        id: OrganizationId,
    ) -> impl Future<Output = Result<OrganizationCurrency, CoreError>> + Send;

    fn set_currency(
        &mut self,
        id: OrganizationId,
        currency: &OrganizationCurrency,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}
