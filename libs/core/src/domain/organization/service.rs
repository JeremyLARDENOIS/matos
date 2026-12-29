use matos_common::CoreError;

use super::{Organization, OrganizationSlug, ports::OrganizationRepository};

pub struct OrganizationService<R> {
    organizations: R,
}

impl<R: OrganizationRepository> OrganizationService<R> {
    pub fn new(organizations: R) -> Self {
        Self { organizations }
    }

    /// The organization whose realm issued a token. An unknown issuer is
    /// `NotFound`: tokens from realms no organization owns are never trusted.
    pub async fn by_issuer(mut self, issuer_url: &str) -> Result<Organization, CoreError> {
        self.organizations
            .find_by_issuer(issuer_url)
            .await?
            .ok_or(CoreError::NotFound)
    }

    /// The distinct, sorted issuer URLs clients may sign in against. With a
    /// slug only that organization's, and none is `NotFound`.
    pub async fn issuers(mut self, slug: Option<&str>) -> Result<Vec<String>, CoreError> {
        let slug = slug
            .map(|slug| OrganizationSlug::try_from(slug.to_owned()))
            .transpose()
            .map_err(|_| CoreError::NotFound)?;
        let issuers = distinct_urls(self.organizations.issuers(slug.clone()).await?);
        if slug.is_some() && issuers.is_empty() {
            return Err(CoreError::NotFound);
        }
        Ok(issuers)
    }
}

fn distinct_urls(mut issuers: Vec<String>) -> Vec<String> {
    issuers.retain(|issuer| issuer.starts_with("http://") || issuer.starts_with("https://"));
    issuers.sort();
    issuers.dedup();
    issuers
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use matos_common::OrganizationId;

    use super::*;
    use crate::{OrganizationSlug, domain::organization::ports::MockOrganizationRepository};

    fn organization() -> Organization {
        Organization {
            id: OrganizationId::new(),
            slug: OrganizationSlug::try_from("demo".to_string()).unwrap(),
            name: "Demo".into(),
            issuer_url: "http://idp/realms/demo".into(),
            created_at: Utc::now(),
        }
    }

    #[tokio::test]
    async fn returns_the_organization_owning_the_issuer() {
        let expected = organization();
        let found = expected.clone();
        let mut repository = MockOrganizationRepository::new();
        repository
            .expect_find_by_issuer()
            .withf(|issuer| issuer == "http://idp/realms/demo")
            .returning(move |_| {
                let found = found.clone();
                Box::pin(async move { Ok(Some(found)) })
            });

        let organization = OrganizationService::new(repository)
            .by_issuer("http://idp/realms/demo")
            .await
            .unwrap();

        assert_eq!(organization, expected);
    }

    fn repository_listing(issuers: &[&str]) -> MockOrganizationRepository {
        let issuers: Vec<String> = issuers.iter().map(|issuer| (*issuer).to_owned()).collect();
        let mut repository = MockOrganizationRepository::new();
        repository.expect_issuers().returning(move |_| {
            let issuers = issuers.clone();
            Box::pin(async move { Ok(issuers) })
        });
        repository
    }

    #[tokio::test]
    async fn issuers_are_sorted_and_distinct() {
        let repository = repository_listing(&[
            "http://idp/realms/b",
            "http://idp/realms/a",
            "http://idp/realms/b",
        ]);

        let issuers = OrganizationService::new(repository)
            .issuers(None)
            .await
            .unwrap();

        assert_eq!(issuers, ["http://idp/realms/a", "http://idp/realms/b"]);
    }

    #[tokio::test]
    async fn the_local_issuer_is_not_listed() {
        let repository = repository_listing(&["matos:local", "http://idp/realms/a"]);

        let issuers = OrganizationService::new(repository)
            .issuers(None)
            .await
            .unwrap();

        assert_eq!(issuers, ["http://idp/realms/a"]);
    }

    #[tokio::test]
    async fn a_slug_without_issuer_is_not_found() {
        let repository = repository_listing(&[]);

        let error = OrganizationService::new(repository)
            .issuers(Some("demo"))
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::NotFound));
    }

    #[tokio::test]
    async fn a_malformed_slug_is_not_found() {
        let error = OrganizationService::new(MockOrganizationRepository::new())
            .issuers(Some("Not A Slug"))
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::NotFound));
    }

    #[tokio::test]
    async fn an_unknown_issuer_is_not_found() {
        let mut repository = MockOrganizationRepository::new();
        repository
            .expect_find_by_issuer()
            .returning(|_| Box::pin(async { Ok(None) }));

        let error = OrganizationService::new(repository)
            .by_issuer("http://evil/realms/x")
            .await
            .unwrap_err();

        assert!(matches!(error, CoreError::NotFound));
    }
}
