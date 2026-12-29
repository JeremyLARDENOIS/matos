use chrono::{DateTime, Utc};
use matos_common::{CardId, CoreError, OrganizationId};

use super::{
    CardActivity, FailingCheck, OpenedPullRequest, RelaunchAttempts, ReviewComment,
    SubmittedReview, trigger::PullHead,
};
use crate::domain::execution::RepositoryRef;

/// The GitHub deliveries already received.
#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait WebhookDeliveryRepository: Send {
    /// Records a delivery; `false` when it was recorded before. Deliveries
    /// older than `forget_before` are dropped.
    fn record(
        &mut self,
        delivery_id: &str,
        event: &str,
        now: DateTime<Utc>,
        forget_before: DateTime<Utc>,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Drops a delivery whose handling failed, so a redelivery is handled.
    fn forget(&mut self, delivery_id: &str) -> impl Future<Output = Result<(), CoreError>> + Send;
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait PullRequestRelaunchRepository: Send {
    /// The organizations connected to this installation.
    fn organizations_of_installation(
        &mut self,
        installation_id: i64,
    ) -> impl Future<Output = Result<Vec<OrganizationId>, CoreError>> + Send;

    /// The latest run of the organization that opened this pull request.
    fn opened(
        &mut self,
        organization_id: OrganizationId,
        repository: &RepositoryRef,
        number: i64,
    ) -> impl Future<Output = Result<Option<OpenedPullRequest>, CoreError>> + Send;

    /// The pull request the latest run of the card opened, its primary
    /// repository's first.
    fn opened_for_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> impl Future<Output = Result<Option<OpenedPullRequest>, CoreError>> + Send;

    /// The attempts of the pull request, created at zero, locked until the
    /// transaction ends.
    fn lock_attempts(
        &mut self,
        opened: &OpenedPullRequest,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<RelaunchAttempts, CoreError>> + Send;

    fn save_attempts(
        &mut self,
        attempts: &RelaunchAttempts,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Clears the attempts of every pull request of the card.
    fn reset_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn card_activity(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> impl Future<Output = Result<CardActivity, CoreError>> + Send;
}

/// What GitHub says about a pull request, read with the installation token.
#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait PullRequestFeedbackSource: Send + Sync {
    fn review(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        number: i64,
        review_id: i64,
    ) -> impl Future<Output = Result<Option<SubmittedReview>, CoreError>> + Send;

    fn review_comments(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        number: i64,
        review_id: i64,
    ) -> impl Future<Output = Result<Vec<ReviewComment>, CoreError>> + Send;

    /// The head of an open pull request; `None` when it is closed or gone.
    fn pull_request_head(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        number: i64,
    ) -> impl Future<Output = Result<Option<PullHead>, CoreError>> + Send;

    fn failing_checks(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        sha: &str,
    ) -> impl Future<Output = Result<Vec<FailingCheck>, CoreError>> + Send;

    /// The log of a GitHub Actions job; `None` when it cannot be read.
    fn job_log(
        &self,
        organization_id: OrganizationId,
        installation_id: i64,
        repository: &RepositoryRef,
        job_id: i64,
    ) -> impl Future<Output = Result<Option<String>, CoreError>> + Send;
}
