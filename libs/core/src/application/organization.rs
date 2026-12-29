use matos_common::{AgentId, CoreError, OrganizationId};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::{
    Organization, OrganizationSlug,
    domain::{
        authorization::Subject,
        card::relations::check_agent,
        organization::{
            currency::{Currency, OrganizationCurrency},
            ports::OrganizationRepository,
            service::OrganizationService,
        },
    },
};

/// The issuer of the organization a service without sign-in acts in. It is
/// not a URL: no key is ever fetched for it.
pub const LOCAL_ISSUER: &str = "matos:local";

impl MatosUseCase {
    /// The organization of a service running without sign-in, created on the
    /// first start with its Généraliste.
    pub async fn ensure_local_organization(&self) -> Result<Organization, CoreError> {
        let organization = self.store_local_organization().await?;
        self.ensure_generalist(organization.id).await?;
        Ok(organization)
    }

    #[transactional(organization)]
    async fn store_local_organization(&self) -> Result<Organization, CoreError> {
        let mut organization_repository = organization_repository;
        let slug = OrganizationSlug::try_from("local".to_owned())
            .map_err(|error| CoreError::Internal(error.to_string()))?;
        organization_repository
            .ensure(&slug, "Local", LOCAL_ISSUER)
            .await
    }

    #[transactional(organization)]
    pub async fn organization_by_issuer(
        &self,
        issuer_url: &str,
    ) -> Result<Organization, CoreError> {
        OrganizationService::new(organization_repository)
            .by_issuer(issuer_url)
            .await
    }

    /// The issuer URLs a client can sign in against, for every organization or
    /// for the one with `slug`. Slugs and ids are never part of the answer.
    #[transactional(organization)]
    pub async fn auth_issuers(&self, slug: Option<&str>) -> Result<Vec<String>, CoreError> {
        OrganizationService::new(organization_repository)
            .issuers(slug)
            .await
    }

    #[transactional(organization)]
    pub async fn default_agent(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Option<AgentId>, CoreError> {
        let mut organization_repository = organization_repository;
        organization_repository.default_agent(organization_id).await
    }

    /// Sets, or with `None` clears, the agent new tasks start with. Only an
    /// administrator of the organization may, and the agent must be one of
    /// its own that is not archived.
    #[transactional(organization, crew_agent)]
    pub async fn set_default_agent(
        &self,
        subject: Subject,
        agent: Option<AgentId>,
    ) -> Result<Option<AgentId>, CoreError> {
        let mut organization_repository = organization_repository;
        let mut crew_agent_repository = crew_agent_repository;
        if !subject.is_admin || subject.actor.is_some() {
            return Err(CoreError::Forbidden {
                reason: Some("only an administrator sets the default agent".into()),
            });
        }
        if let Some(agent) = agent {
            check_agent(&mut crew_agent_repository, subject.organization_id, agent).await?;
        }
        organization_repository
            .set_default_agent(subject.organization_id, agent)
            .await?;
        Ok(agent)
    }

    #[transactional(organization)]
    pub async fn organization_currency(
        &self,
        organization_id: OrganizationId,
    ) -> Result<OrganizationCurrency, CoreError> {
        let mut organization_repository = organization_repository;
        organization_repository.currency(organization_id).await
    }

    #[transactional(organization)]
    pub async fn set_organization_currency(
        &self,
        subject: Subject,
        currency: &str,
        usd_rate: f64,
    ) -> Result<OrganizationCurrency, CoreError> {
        let mut organization_repository = organization_repository;
        if !subject.is_admin || subject.actor.is_some() {
            return Err(CoreError::Forbidden {
                reason: Some("only an administrator sets the currency".into()),
            });
        }
        let checked = OrganizationCurrency::checked(Currency::parse(currency)?, usd_rate)?;
        organization_repository
            .set_currency(subject.organization_id, &checked)
            .await?;
        organization_repository
            .currency(subject.organization_id)
            .await
    }
}
