use matos_common::{CoreError, OrganizationId};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::{
    domain::{
        authorization::Subject,
        provider::{KeyScope, KeySummary, ProviderKey, ports::ProviderKeyRepository},
        user_provider::{
            UserProviderGroup, UserProviderPreference,
            ports::UserPreferenceRepository,
            service::{PutPreferences, PutUserProvider, UserProviderService},
        },
    },
    infrastructure::{
        provider::postgres::PgProviderKeyRepository,
        user_provider::postgres::PgUserPreferenceRepository,
    },
};

impl MatosUseCase {
    #[transactional(authz)]
    pub async fn list_user_providers(
        &self,
        subject: Subject,
    ) -> Result<Vec<UserProviderGroup>, CoreError> {
        let keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        let preferences = PgUserPreferenceRepository::new(&tx);
        UserProviderService::new(keys, preferences, authz)
            .list(subject)
            .await
    }

    /// Connects a provider on the member's side with its first key and their
    /// preference for it, or replaces that key's secret.
    #[transactional(authz)]
    pub async fn put_user_provider(
        &self,
        command: PutUserProvider,
    ) -> Result<KeySummary, CoreError> {
        let keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        let preferences = PgUserPreferenceRepository::new(&tx);
        UserProviderService::new(keys, preferences, authz)
            .put(command)
            .await
    }

    #[transactional(authz)]
    pub async fn put_user_provider_preferences(
        &self,
        command: PutPreferences,
    ) -> Result<UserProviderPreference, CoreError> {
        let keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        let preferences = PgUserPreferenceRepository::new(&tx);
        UserProviderService::new(keys, preferences, authz)
            .put_preferences(command)
            .await
    }

    /// For the worker, which acts for no user: every key the initiator of a
    /// run connected. Never reachable from an API handler.
    #[transactional()]
    pub async fn user_credentials_of(
        &self,
        organization_id: OrganizationId,
        subject: &str,
    ) -> Result<Vec<ProviderKey>, CoreError> {
        let mut keys = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        keys.list(
            organization_id,
            &KeyScope::Member {
                subject: subject.to_owned(),
            },
            None,
        )
        .await
    }

    /// For the worker, which acts for no user: what the initiator of a run
    /// chose for each provider.
    #[transactional()]
    pub async fn user_preferences_of(
        &self,
        organization_id: OrganizationId,
        subject: &str,
    ) -> Result<Vec<UserProviderPreference>, CoreError> {
        let mut preferences = PgUserPreferenceRepository::new(&tx);
        preferences.list(organization_id, subject).await
    }
}
