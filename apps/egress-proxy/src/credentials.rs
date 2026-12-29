use std::future::Future;

use chrono::{DateTime, Utc};
use matos_common::{OrganizationId, ProviderKeyId, RunId};
use matos_core::{
    MatosUseCase,
    domain::{
        agent::SecretToken,
        budget::BudgetReservation,
        execution::{ExecutionMode, RepositoryRef, TaskGrant},
        provider::ProviderKind,
        run::step::Pricing,
    },
};
use matos_github::GithubApps;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct CredentialsError(pub String);

impl CredentialsError {
    fn from_display(error: impl std::fmt::Display) -> Self {
        Self(error.to_string())
    }
}

pub trait Credentials: Send + Sync + 'static {
    fn grant(
        &self,
        token_sha256: [u8; 32],
    ) -> impl Future<Output = Result<Option<TaskGrant>, CredentialsError>> + Send;

    /// The provider keys of the run in the order to try them: those chosen for
    /// its agent and no others, else its initiator's own, then the organization's.
    fn executor_keys(
        &self,
        provider: ProviderKind,
        grant: &TaskGrant,
    ) -> impl Future<Output = Result<Vec<(ProviderKeyId, SecretToken)>, CredentialsError>> + Send;

    /// Writes the pause of a key in the database, where every replica reads it.
    fn pause_key(
        &self,
        organization_id: OrganizationId,
        key: ProviderKeyId,
        until: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CredentialsError>> + Send;

    /// Records the key an executor run's step went out with.
    fn record_key(
        &self,
        run_id: RunId,
        organization_id: OrganizationId,
        key: ProviderKeyId,
    ) -> impl Future<Output = Result<(), CredentialsError>> + Send;

    /// An installation token over the run's repository; a read-only run gets
    /// one that can only read its contents.
    fn github_token(
        &self,
        organization_id: OrganizationId,
        repository: &RepositoryRef,
        mode: ExecutionMode,
    ) -> impl Future<Output = Result<Option<SecretToken>, CredentialsError>> + Send;

    /// The member's own GitHub access token, read as stored: never refreshed here.
    fn member_github_token(
        &self,
        organization_id: OrganizationId,
        subject: &str,
    ) -> impl Future<Output = Result<Option<SecretToken>, CredentialsError>> + Send;

    /// Holds the estimated cost of one call against the month's budgets; the
    /// database decides, a refusal is an answer and not an error.
    fn reserve(
        &self,
        run_id: RunId,
        organization_id: OrganizationId,
        estimate_micros: i64,
    ) -> impl Future<Output = Result<BudgetReservation, CredentialsError>> + Send;

    fn model_prices(
        &self,
        organization_id: OrganizationId,
    ) -> impl Future<Output = Result<Vec<(ProviderKind, String, Pricing)>, CredentialsError>> + Send;

    fn settle(
        &self,
        reservation: BudgetReservation,
        actual_micros: i64,
    ) -> impl Future<Output = Result<(), CredentialsError>> + Send;
}

pub struct Live {
    usecase: MatosUseCase,
    github: GithubApps,
}

impl Live {
    pub fn new(usecase: MatosUseCase, github: GithubApps) -> Self {
        Self { usecase, github }
    }
}

impl Credentials for Live {
    async fn grant(&self, token_sha256: [u8; 32]) -> Result<Option<TaskGrant>, CredentialsError> {
        self.usecase
            .find_task_grant(token_sha256)
            .await
            .map_err(CredentialsError::from_display)
    }

    async fn executor_keys(
        &self,
        provider: ProviderKind,
        grant: &TaskGrant,
    ) -> Result<Vec<(ProviderKeyId, SecretToken)>, CredentialsError> {
        Ok(self
            .usecase
            .executor_keys(
                grant.organization_id,
                grant.initiated_by.as_deref(),
                &grant.provider_keys,
                provider,
            )
            .await
            .map_err(CredentialsError::from_display)?
            .into_iter()
            .filter_map(|access| Some((access.key?, access.secret)))
            .collect())
    }

    async fn pause_key(
        &self,
        organization_id: OrganizationId,
        key: ProviderKeyId,
        until: DateTime<Utc>,
    ) -> Result<(), CredentialsError> {
        self.usecase
            .cool_down_key(organization_id, key, until)
            .await
            .map_err(CredentialsError::from_display)
    }

    async fn record_key(
        &self,
        run_id: RunId,
        organization_id: OrganizationId,
        key: ProviderKeyId,
    ) -> Result<(), CredentialsError> {
        self.usecase
            .record_executor_key(organization_id, run_id, key)
            .await
            .map_err(CredentialsError::from_display)
    }

    async fn github_token(
        &self,
        organization_id: OrganizationId,
        repository: &RepositoryRef,
        mode: ExecutionMode,
    ) -> Result<Option<SecretToken>, CredentialsError> {
        let Some(github) = self
            .github
            .client(organization_id)
            .await
            .map_err(CredentialsError::from_display)?
        else {
            return Ok(None);
        };
        let Some(installation) = self
            .usecase
            .github_installation_for(organization_id)
            .await
            .map_err(CredentialsError::from_display)?
        else {
            return Ok(None);
        };
        let token = match mode {
            ExecutionMode::Change => {
                github
                    .installation_token(installation.installation_id, repository)
                    .await
            }
            ExecutionMode::Audit => {
                github
                    .read_only_installation_token(installation.installation_id, repository)
                    .await
            }
        }
        .map_err(CredentialsError::from_display)?;
        Ok(Some(token.token))
    }

    async fn member_github_token(
        &self,
        organization_id: OrganizationId,
        subject: &str,
    ) -> Result<Option<SecretToken>, CredentialsError> {
        self.usecase
            .member_git_access_token(organization_id, subject)
            .await
            .map_err(CredentialsError::from_display)
    }

    async fn reserve(
        &self,
        run_id: RunId,
        organization_id: OrganizationId,
        estimate_micros: i64,
    ) -> Result<BudgetReservation, CredentialsError> {
        self.usecase
            .hold_for_run(run_id, organization_id, estimate_micros)
            .await
            .map_err(CredentialsError::from_display)
    }

    async fn model_prices(
        &self,
        organization_id: OrganizationId,
    ) -> Result<Vec<(ProviderKind, String, Pricing)>, CredentialsError> {
        self.usecase
            .stored_model_prices(organization_id)
            .await
            .map_err(CredentialsError::from_display)
    }

    async fn settle(
        &self,
        reservation: BudgetReservation,
        actual_micros: i64,
    ) -> Result<(), CredentialsError> {
        self.usecase
            .settle_reservation(reservation.id, actual_micros)
            .await
            .map(|_| ())
            .map_err(CredentialsError::from_display)
    }
}
