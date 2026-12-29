use chrono::{DateTime, Utc};
use matos_common::{ApiTokenId, CoreError, OrganizationId};

use super::{ApiToken, TokenHash};

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait ApiTokenRepository: Send {
    fn insert(&mut self, token: &ApiToken) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// The tokens neither revoked nor expired at `now`, newest first; those of
    /// one member, or of the whole organization when `member_subject` is `None`.
    fn list_active(
        &mut self,
        organization_id: OrganizationId,
        member_subject: Option<String>,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<Vec<ApiToken>, CoreError>> + Send;

    fn find(
        &mut self,
        organization_id: OrganizationId,
        id: ApiTokenId,
    ) -> impl Future<Output = Result<Option<ApiToken>, CoreError>> + Send;

    /// Marks it revoked at `at`; a token already revoked keeps its first date.
    fn revoke(
        &mut self,
        organization_id: OrganizationId,
        id: ApiTokenId,
        at: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Across organizations: the secret alone designates the token.
    fn find_by_hash(
        &mut self,
        hash: &TokenHash,
    ) -> impl Future<Output = Result<Option<ApiToken>, CoreError>> + Send;
}
