use matos_common::{CoreError, OrganizationId};

use super::UserProviderPreference;
use crate::domain::provider::ProviderKind;

pub trait UserPreferenceRepository: Send {
    /// Makes the preference the owner's only default when it is flagged one.
    fn upsert(
        &mut self,
        preference: &UserProviderPreference,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn list(
        &mut self,
        organization_id: OrganizationId,
        subject: &str,
    ) -> impl Future<Output = Result<Vec<UserProviderPreference>, CoreError>> + Send;

    fn delete(
        &mut self,
        organization_id: OrganizationId,
        subject: &str,
        kind: ProviderKind,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn set_default(
        &mut self,
        organization_id: OrganizationId,
        subject: &str,
        kind: ProviderKind,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}
