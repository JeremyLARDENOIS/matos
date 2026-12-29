use matos_common::{AgentId, CoreError, OrganizationId};
use matos_macros::repository;

use super::model::OrganizationRow;
use crate::{
    Organization, OrganizationSlug,
    domain::organization::{
        currency::{Currency, OrganizationCurrency},
        ports::OrganizationRepository,
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

#[repository(domain = Organization, backend = Postgres)]
pub struct PgOrganizationRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgOrganizationRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl OrganizationRepository for PgOrganizationRepository<'_> {
    async fn find_by_issuer(
        &mut self,
        issuer_url: &str,
    ) -> Result<Option<Organization>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            OrganizationRow,
            r#"
            SELECT id, slug, name, issuer_url, created_at
            FROM organizations
            WHERE issuer_url = $1
            "#,
            issuer_url,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Organization::try_from)
        .transpose()
    }

    async fn issuers(&mut self, slug: Option<OrganizationSlug>) -> Result<Vec<String>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar::<_, String>(
            "SELECT DISTINCT issuer_url FROM organizations \
             WHERE ($1::text IS NULL OR slug = $1) ORDER BY issuer_url",
        )
        .bind(slug.as_ref().map(OrganizationSlug::as_str))
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn ensure(
        &mut self,
        slug: &OrganizationSlug,
        name: &str,
        issuer_url: &str,
    ) -> Result<Organization, CoreError> {
        let mut tx = self.tx.lock().await;
        // The no-op update makes RETURNING give the existing row back.
        sqlx::query_as!(
            OrganizationRow,
            r#"
            INSERT INTO organizations (id, slug, name, issuer_url)
            VALUES ($1, $2, $3, $4)
            ON CONFLICT (issuer_url) DO UPDATE SET issuer_url = EXCLUDED.issuer_url
            RETURNING id, slug, name, issuer_url, created_at
            "#,
            OrganizationId::new().0,
            slug.as_str(),
            name,
            issuer_url,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
        .and_then(Organization::try_from)
    }

    async fn find(&mut self, id: OrganizationId) -> Result<Option<Organization>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            OrganizationRow,
            "SELECT id, slug, name, issuer_url, created_at FROM organizations WHERE id = $1",
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Organization::try_from)
        .transpose()
    }

    async fn default_agent(&mut self, id: OrganizationId) -> Result<Option<AgentId>, CoreError> {
        let mut tx = self.tx.lock().await;
        let found = sqlx::query_scalar!(
            "SELECT default_agent_id FROM organizations WHERE id = $1",
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(found.flatten().map(AgentId))
    }

    async fn set_default_agent(
        &mut self,
        id: OrganizationId,
        agent: Option<AgentId>,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE organizations SET default_agent_id = $2 WHERE id = $1",
            id.0,
            agent.map(|agent| agent.0),
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(())
    }

    async fn attachment_max_bytes(&mut self, id: OrganizationId) -> Result<u64, CoreError> {
        let mut tx = self.tx.lock().await;
        let found = sqlx::query_scalar!(
            "SELECT attachment_max_bytes FROM organizations WHERE id = $1",
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .ok_or(CoreError::NotFound)?;
        u64::try_from(found)
            .map_err(|_| CoreError::Internal("stored attachment limit is negative".into()))
    }

    async fn set_attachment_max_bytes(
        &mut self,
        id: OrganizationId,
        max_bytes: u64,
    ) -> Result<(), CoreError> {
        let max_bytes = i64::try_from(max_bytes)
            .map_err(|_| CoreError::Invalid("the attachment limit is too large".into()))?;
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE organizations SET attachment_max_bytes = $2 WHERE id = $1",
            id.0,
            max_bytes,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(())
    }

    async fn currency(&mut self, id: OrganizationId) -> Result<OrganizationCurrency, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query!(
            r#"SELECT currency, usd_rate::float8 AS "usd_rate!", usd_rate_updated_at
            FROM organizations WHERE id = $1"#,
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .ok_or(CoreError::NotFound)?;
        Ok(OrganizationCurrency {
            currency: Currency::parse(&row.currency)
                .map_err(|error| CoreError::Internal(error.to_string()))?,
            usd_rate: row.usd_rate,
            updated_at: row.usd_rate_updated_at,
        })
    }

    async fn set_currency(
        &mut self,
        id: OrganizationId,
        currency: &OrganizationCurrency,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE organizations
            SET currency = $2, usd_rate = $3::float8::numeric, usd_rate_updated_at = now()
            WHERE id = $1",
            id.0,
            currency.currency.code(),
            currency.usd_rate,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(())
    }
}
