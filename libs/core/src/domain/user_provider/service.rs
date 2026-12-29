use matos_common::{CoreError, ProviderKeyId};

use super::{
    UserProviderGroup, UserProviderPreference, ports::UserPreferenceRepository,
    validate_default_model,
};
use crate::domain::{
    agent::SecretToken,
    authorization::{AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require},
    provider::{
        KeySummary, ProviderKind,
        keys::{KeyOwner, KeyService},
        ports::ProviderKeyRepository,
    },
};

/// Connects a provider with its first key and the member's preference for it.
#[derive(Debug, Clone)]
pub struct PutUserProvider {
    pub subject: Subject,
    pub kind: ProviderKind,
    pub secret: Option<SecretToken>,
    pub base_url: Option<String>,
    pub default_model: String,
    pub is_default: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct PutPreferences {
    pub subject: Subject,
    pub kind: ProviderKind,
    pub default_model: String,
    pub is_default: Option<bool>,
}

/// Every operation is scoped to the caller's own subject: there is no way to
/// name another user.
pub struct UserProviderService<'a, K, U, A> {
    keys: KeyService<'a, K, A>,
    preferences: U,
    authorizer: &'a A,
}

impl<'a, K, U, A> UserProviderService<'a, K, U, A>
where
    K: ProviderKeyRepository,
    U: UserPreferenceRepository,
    A: Authorizer,
{
    pub fn new(keys: K, preferences: U, authorizer: &'a A) -> Self {
        Self {
            keys: KeyService::new(keys, authorizer),
            preferences,
            authorizer,
        }
    }

    pub async fn list(mut self, subject: Subject) -> Result<Vec<UserProviderGroup>, CoreError> {
        let groups = self.keys.list(&subject, KeyOwner::Member).await?;
        let preferences = self
            .preferences
            .list(subject.organization_id, &subject.id)
            .await?;
        Ok(groups
            .into_iter()
            .map(|group| UserProviderGroup {
                preference: preferences
                    .iter()
                    .find(|preference| preference.kind == group.kind)
                    .cloned(),
                group,
            })
            .collect())
    }

    pub async fn put_preferences(
        mut self,
        command: PutPreferences,
    ) -> Result<UserProviderPreference, CoreError> {
        self.require(&command.subject).await?;
        let connected = self.keys.list(&command.subject, KeyOwner::Member).await?;
        if !connected.iter().any(|group| group.kind == command.kind) {
            return Err(CoreError::NotFound);
        }
        self.store(
            &command.subject,
            command.kind,
            &command.default_model,
            command.is_default,
        )
        .await
    }

    pub async fn put(mut self, command: PutUserProvider) -> Result<KeySummary, CoreError> {
        let subject = command.subject;
        self.require(&subject).await?;
        validate_default_model(&command.default_model)?;
        let key = self
            .keys
            .put_primary(
                &subject,
                KeyOwner::Member,
                command.kind,
                command.secret,
                command.base_url,
            )
            .await?;
        self.store(
            &subject,
            command.kind,
            &command.default_model,
            command.is_default,
        )
        .await?;
        Ok(key)
    }

    /// Deleting a provider's last key drops the member's preference for it; the
    /// default moves to another connected provider when it was this one.
    pub async fn delete_key(
        mut self,
        subject: Subject,
        id: ProviderKeyId,
    ) -> Result<(), CoreError> {
        self.keys.delete(&subject, KeyOwner::Member, id).await?;
        let connected: Vec<ProviderKind> = self
            .keys
            .list(&subject, KeyOwner::Member)
            .await?
            .into_iter()
            .map(|group| group.kind)
            .collect();
        let preferences = self
            .preferences
            .list(subject.organization_id, &subject.id)
            .await?;
        let mut remaining = Vec::new();
        for preference in preferences {
            if connected.contains(&preference.kind) {
                remaining.push(preference);
            } else {
                self.preferences
                    .delete(subject.organization_id, &subject.id, preference.kind)
                    .await?;
            }
        }
        if !remaining.iter().any(|preference| preference.is_default)
            && let Some(next) = remaining.first()
        {
            self.preferences
                .set_default(subject.organization_id, &subject.id, next.kind)
                .await?;
        }
        Ok(())
    }

    async fn store(
        &mut self,
        subject: &Subject,
        kind: ProviderKind,
        default_model: &str,
        is_default: Option<bool>,
    ) -> Result<UserProviderPreference, CoreError> {
        let default_model = validate_default_model(default_model)?;
        let existing = self
            .preferences
            .list(subject.organization_id, &subject.id)
            .await?;
        let other_default = existing
            .iter()
            .any(|preference| preference.kind != kind && preference.is_default);
        let preference = UserProviderPreference {
            organization_id: subject.organization_id,
            subject: subject.id.clone(),
            kind,
            default_model,
            is_default: is_default == Some(true) || !other_default,
        };
        self.preferences.upsert(&preference).await?;
        Ok(preference)
    }

    async fn require(&self, subject: &Subject) -> Result<(), CoreError> {
        require(
            self.authorizer,
            AccessRequest::new(
                subject.clone(),
                Action::UserProviderManage,
                ResourceKind::UserProvider,
                None,
            ),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use matos_common::OrganizationId;

    use super::*;
    use crate::domain::{
        authorization::Decision,
        provider::{
            KeyPriority,
            keys::{AddKey, ChangeKey},
            memory::MemoryKeys,
        },
    };

    struct Allow;

    impl Authorizer for Allow {
        async fn evaluate(&self, _: &AccessRequest) -> Result<Decision, CoreError> {
            Ok(Decision::Allow)
        }
    }

    #[derive(Clone, Default)]
    struct Memory {
        keys: MemoryKeys,
        rows: Arc<Mutex<Vec<UserProviderPreference>>>,
    }

    fn poisoned<T>(_: std::sync::PoisonError<T>) -> CoreError {
        CoreError::Internal("poisoned".into())
    }

    impl UserPreferenceRepository for Memory {
        async fn upsert(&mut self, preference: &UserProviderPreference) -> Result<(), CoreError> {
            let mut rows = self.rows.lock().map_err(poisoned)?;
            if preference.is_default {
                rows.iter_mut().for_each(|row| row.is_default = false);
            }
            rows.retain(|row| row.kind != preference.kind);
            rows.push(preference.clone());
            Ok(())
        }

        async fn list(
            &mut self,
            _: OrganizationId,
            _: &str,
        ) -> Result<Vec<UserProviderPreference>, CoreError> {
            let mut rows = self.rows.lock().map_err(poisoned)?.clone();
            rows.sort_by_key(|row| ProviderKind::ALL.iter().position(|kind| *kind == row.kind));
            Ok(rows)
        }

        async fn delete(
            &mut self,
            _: OrganizationId,
            _: &str,
            kind: ProviderKind,
        ) -> Result<(), CoreError> {
            self.rows
                .lock()
                .map_err(poisoned)?
                .retain(|row| row.kind != kind);
            Ok(())
        }

        async fn set_default(
            &mut self,
            _: OrganizationId,
            _: &str,
            kind: ProviderKind,
        ) -> Result<(), CoreError> {
            let mut rows = self.rows.lock().map_err(poisoned)?;
            rows.iter_mut()
                .for_each(|row| row.is_default = row.kind == kind);
            Ok(())
        }
    }

    fn service(memory: &Memory) -> UserProviderService<'static, MemoryKeys, Memory, Allow> {
        UserProviderService::new(memory.keys.clone(), memory.clone(), &Allow)
    }

    fn subject() -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id: OrganizationId::new(),
            actor: None,
            is_admin: false,
        }
    }

    fn put(subject: &Subject, kind: ProviderKind, is_default: Option<bool>) -> PutUserProvider {
        PutUserProvider {
            subject: subject.clone(),
            kind,
            secret: Some(SecretToken::new("sk-ant-api03-abcdefgh1234")),
            base_url: (kind == ProviderKind::OpenAiCompatible)
                .then(|| "https://generativelanguage.googleapis.com/v1beta/openai".into()),
            default_model: "some-model".into(),
            is_default,
        }
    }

    async fn connect(memory: &Memory, command: PutUserProvider) -> KeySummary {
        service(memory).put(command).await.unwrap()
    }

    async fn listed(memory: &Memory, subject: &Subject) -> Vec<UserProviderGroup> {
        service(memory).list(subject.clone()).await.unwrap()
    }

    fn defaults(groups: &[UserProviderGroup]) -> usize {
        groups
            .iter()
            .filter(|group| group.preference.as_ref().is_some_and(|p| p.is_default))
            .count()
    }

    #[tokio::test]
    async fn the_first_connection_becomes_the_default_and_shows_only_a_preview() {
        let memory = Memory::default();
        let subject = subject();
        let key = connect(&memory, put(&subject, ProviderKind::Anthropic, None)).await;
        assert_eq!(key.preview, "…1234");
        assert!(!format!("{key:?}").contains("abcdefgh"));
        let groups = listed(&memory, &subject).await;
        assert_eq!(defaults(&groups), 1);
    }

    #[tokio::test]
    async fn a_later_connection_is_not_the_default_unless_asked() {
        let memory = Memory::default();
        let subject = subject();
        connect(&memory, put(&subject, ProviderKind::Anthropic, None)).await;
        connect(&memory, put(&subject, ProviderKind::Mistral, None)).await;
        let groups = listed(&memory, &subject).await;
        let mistral = groups
            .iter()
            .find(|group| group.group.kind == ProviderKind::Mistral)
            .and_then(|group| group.preference.as_ref())
            .unwrap();
        assert!(!mistral.is_default);
        connect(
            &memory,
            put(&subject, ProviderKind::OpenAiCompatible, Some(true)),
        )
        .await;
        let groups = listed(&memory, &subject).await;
        assert_eq!(defaults(&groups), 1);
        let default = groups
            .iter()
            .find(|group| group.preference.as_ref().is_some_and(|p| p.is_default))
            .unwrap();
        assert_eq!(default.group.kind, ProviderKind::OpenAiCompatible);
    }

    #[tokio::test]
    async fn the_only_default_cannot_be_unset_by_a_put() {
        let memory = Memory::default();
        let subject = subject();
        connect(&memory, put(&subject, ProviderKind::Anthropic, None)).await;
        connect(&memory, put(&subject, ProviderKind::Anthropic, Some(false))).await;
        assert_eq!(defaults(&listed(&memory, &subject).await), 1);
    }

    #[tokio::test]
    async fn deleting_the_last_key_of_the_default_promotes_another_connection() {
        let memory = Memory::default();
        let subject = subject();
        let first = connect(&memory, put(&subject, ProviderKind::Anthropic, None)).await;
        connect(&memory, put(&subject, ProviderKind::Mistral, None)).await;
        service(&memory)
            .delete_key(subject.clone(), first.id)
            .await
            .unwrap();
        let groups = listed(&memory, &subject).await;
        assert_eq!(groups.len(), 1);
        assert!(groups[0].preference.as_ref().unwrap().is_default);
        assert_eq!(memory.rows.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn deleting_one_of_two_keys_keeps_the_preference() {
        let memory = Memory::default();
        let subject = subject();
        let first = connect(&memory, put(&subject, ProviderKind::Anthropic, None)).await;
        KeyService::new(memory.keys.clone(), &Allow)
            .add(AddKey {
                subject: subject.clone(),
                owner: KeyOwner::Member,
                kind: ProviderKind::Anthropic,
                label: "spare".into(),
                secret: SecretToken::new("sk-ant-api03-zzzzzzzz9999"),
                base_url: None,
                priority: KeyPriority::try_from(3).unwrap(),
            })
            .await
            .unwrap();
        service(&memory)
            .delete_key(subject.clone(), first.id)
            .await
            .unwrap();
        let groups = listed(&memory, &subject).await;
        assert_eq!(groups[0].group.keys.len(), 1);
        assert!(groups[0].preference.as_ref().unwrap().is_default);
    }

    #[tokio::test]
    async fn deleting_or_changing_a_missing_key_is_not_found() {
        let memory = Memory::default();
        let subject = subject();
        let deleted = service(&memory)
            .delete_key(subject.clone(), ProviderKeyId::new())
            .await;
        assert!(matches!(deleted, Err(CoreError::NotFound)));
        let changed = KeyService::new(memory.keys.clone(), &Allow)
            .change(ChangeKey {
                subject,
                owner: KeyOwner::Member,
                id: ProviderKeyId::new(),
                label: None,
                priority: None,
                enabled: Some(false),
            })
            .await;
        assert!(matches!(changed, Err(CoreError::NotFound)));
    }

    #[tokio::test]
    async fn omitting_the_key_keeps_the_stored_one_and_its_preview() {
        let memory = Memory::default();
        let subject = subject();
        connect(&memory, put(&subject, ProviderKind::Anthropic, None)).await;
        connect(&memory, put(&subject, ProviderKind::Mistral, None)).await;
        let mut command = put(&subject, ProviderKind::Mistral, Some(true));
        command.secret = None;
        command.default_model = "other-model".into();
        let kept = connect(&memory, command).await;
        assert_eq!(kept.preview, "…1234");
        let groups = listed(&memory, &subject).await;
        assert_eq!(defaults(&groups), 1);
        let mistral = groups
            .iter()
            .find(|group| group.group.kind == ProviderKind::Mistral)
            .unwrap();
        assert_eq!(
            mistral.preference.as_ref().unwrap().default_model,
            "other-model"
        );
        assert_eq!(mistral.group.keys.len(), 1);
    }

    #[tokio::test]
    async fn omitting_the_key_of_a_new_hosted_connection_is_refused() {
        let memory = Memory::default();
        let subject = subject();
        let mut command = put(&subject, ProviderKind::Anthropic, None);
        command.secret = None;
        let refused = service(&memory).put(command).await;
        assert!(matches!(refused, Err(CoreError::Invalid(_))));
        let mut command = put(&subject, ProviderKind::OpenAiCompatible, None);
        command.secret = None;
        assert!(connect(&memory, command).await.preview.is_empty());
    }

    #[tokio::test]
    async fn an_invalid_default_model_or_url_is_refused() {
        let memory = Memory::default();
        let subject = subject();
        let mut command = put(&subject, ProviderKind::Anthropic, None);
        command.default_model = "Claude Sonnet 5.5".into();
        let refused = service(&memory).put(command).await;
        assert!(matches!(refused, Err(CoreError::Invalid(_))));
        let mut command = put(&subject, ProviderKind::OpenAiCompatible, None);
        command.base_url = Some("http://127.0.0.1:11434/v1".into());
        let refused = service(&memory).put(command).await;
        assert!(matches!(refused, Err(CoreError::Invalid(_))));
    }

    #[tokio::test]
    async fn preferences_need_a_key_of_that_provider() {
        let memory = Memory::default();
        let subject = subject();
        let refused = service(&memory)
            .put_preferences(PutPreferences {
                subject: subject.clone(),
                kind: ProviderKind::Anthropic,
                default_model: "claude-sonnet-5-5".into(),
                is_default: None,
            })
            .await;
        assert!(matches!(refused, Err(CoreError::NotFound)));
        connect(&memory, put(&subject, ProviderKind::Anthropic, None)).await;
        let stored = service(&memory)
            .put_preferences(PutPreferences {
                subject,
                kind: ProviderKind::Anthropic,
                default_model: "claude-sonnet-5-5".into(),
                is_default: Some(true),
            })
            .await
            .unwrap();
        assert_eq!(stored.default_model, "claude-sonnet-5-5");
        assert!(stored.is_default);
    }
}
