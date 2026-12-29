use chrono::Utc;
use matos_common::{CoreError, ProviderKeyId};

use super::{
    KeyPriority, KeyScope, KeySummary, ProviderAccess, ProviderKey, ProviderKind, RoutingStrategy,
    ports::ProviderKeyRepository, preview, service::validate_provider,
};
use crate::domain::{
    agent::SecretToken,
    authorization::{AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require},
    user_provider::validate_user_provider,
};

pub const LABEL_MAX_CHARS: usize = 100;

/// Whose keys an operation works on. A member only ever reaches their own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyOwner {
    Organization,
    Member,
}

impl KeyOwner {
    pub fn scope_of(self, subject: &Subject) -> KeyScope {
        match self {
            Self::Organization => KeyScope::Organization,
            Self::Member => KeyScope::Member {
                subject: subject.id.clone(),
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct AddKey {
    pub subject: Subject,
    pub owner: KeyOwner,
    pub kind: ProviderKind,
    pub label: String,
    pub secret: SecretToken,
    pub base_url: Option<String>,
    pub priority: KeyPriority,
}

#[derive(Debug, Clone)]
pub struct ChangeKey {
    pub subject: Subject,
    pub owner: KeyOwner,
    pub id: ProviderKeyId,
    pub label: Option<String>,
    pub priority: Option<KeyPriority>,
    pub enabled: Option<bool>,
}

/// The keys of one provider in one scope, with how they are picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderGroup {
    pub kind: ProviderKind,
    pub strategy: RoutingStrategy,
    pub keys: Vec<KeySummary>,
}

pub struct KeyService<'a, K, A> {
    keys: K,
    authorizer: &'a A,
}

fn checked_label(label: &str) -> Result<String, CoreError> {
    let label = label.trim();
    if label.chars().count() > LABEL_MAX_CHARS {
        return Err(CoreError::Invalid(format!(
            "label must hold at most {LABEL_MAX_CHARS} characters"
        )));
    }
    Ok(label.to_owned())
}

fn preview_of(secret: &SecretToken) -> String {
    match secret.expose() {
        "" => String::new(),
        key => preview(key),
    }
}

fn validated(
    owner: KeyOwner,
    kind: ProviderKind,
    secret: &SecretToken,
    base_url: Option<String>,
) -> Result<Option<String>, CoreError> {
    match owner {
        KeyOwner::Organization => validate_provider(kind, secret, base_url),
        KeyOwner::Member => validate_user_provider(kind, secret, base_url),
    }
}

impl<'a, K, A> KeyService<'a, K, A>
where
    K: ProviderKeyRepository,
    A: Authorizer,
{
    pub fn new(keys: K, authorizer: &'a A) -> Self {
        Self { keys, authorizer }
    }

    pub async fn list(
        &mut self,
        subject: &Subject,
        owner: KeyOwner,
    ) -> Result<Vec<ProviderGroup>, CoreError> {
        self.require(subject, owner, false).await?;
        let scope = owner.scope_of(subject);
        let keys = self
            .keys
            .list(subject.organization_id, &scope, None)
            .await?;
        let mut groups = Vec::new();
        for kind in ProviderKind::ALL {
            let of_kind: Vec<KeySummary> = keys
                .iter()
                .filter(|key| key.kind == kind)
                .map(KeySummary::from)
                .collect();
            if of_kind.is_empty() {
                continue;
            }
            let strategy = self
                .keys
                .strategy(subject.organization_id, &scope, kind)
                .await?;
            groups.push(ProviderGroup {
                kind,
                strategy,
                keys: of_kind,
            });
        }
        Ok(groups)
    }

    pub async fn add(&mut self, command: AddKey) -> Result<KeySummary, CoreError> {
        self.require(&command.subject, command.owner, true).await?;
        let label = checked_label(&command.label)?;
        let base_url = validated(
            command.owner,
            command.kind,
            &command.secret,
            command.base_url,
        )?;
        let key = ProviderKey {
            id: ProviderKeyId::new(),
            organization_id: command.subject.organization_id,
            scope: command.owner.scope_of(&command.subject),
            kind: command.kind,
            label,
            preview: preview_of(&command.secret),
            secret: command.secret,
            base_url,
            priority: command.priority,
            enabled: true,
            cooldown_until: None,
            last_used_at: None,
            created_by: command.subject.id,
            updated_at: Utc::now(),
        };
        self.keys.insert(&key).await?;
        Ok(KeySummary::from(&key))
    }

    pub async fn change(&mut self, command: ChangeKey) -> Result<KeySummary, CoreError> {
        self.require(&command.subject, command.owner, true).await?;
        let mut key = self
            .owned(&command.subject, command.owner, command.id)
            .await?;
        if let Some(label) = &command.label {
            key.label = checked_label(label)?;
        }
        if let Some(priority) = command.priority {
            key.priority = priority;
        }
        if let Some(enabled) = command.enabled {
            key.enabled = enabled;
        }
        key.updated_at = Utc::now();
        self.keys.update(&key).await?;
        Ok(KeySummary::from(&key))
    }

    pub async fn delete(
        &mut self,
        subject: &Subject,
        owner: KeyOwner,
        id: ProviderKeyId,
    ) -> Result<ProviderKind, CoreError> {
        self.require(subject, owner, true).await?;
        let key = self.owned(subject, owner, id).await?;
        if self.keys.delete(subject.organization_id, id).await? {
            Ok(key.kind)
        } else {
            Err(CoreError::NotFound)
        }
    }

    pub async fn access(
        &mut self,
        subject: &Subject,
        owner: KeyOwner,
        id: ProviderKeyId,
    ) -> Result<ProviderAccess, CoreError> {
        self.require(subject, owner, true).await?;
        self.owned(subject, owner, id)
            .await
            .map(ProviderAccess::from)
    }

    pub async fn set_strategy(
        &mut self,
        subject: &Subject,
        owner: KeyOwner,
        kind: ProviderKind,
        strategy: RoutingStrategy,
    ) -> Result<(), CoreError> {
        self.require(subject, owner, true).await?;
        self.keys
            .set_strategy(
                subject.organization_id,
                &owner.scope_of(subject),
                kind,
                strategy,
            )
            .await
    }

    /// Sets the secret and endpoint of the scope's first key of `kind`, adding
    /// a key when there is none. `None` keeps the stored secret.
    pub async fn put_primary(
        &mut self,
        subject: &Subject,
        owner: KeyOwner,
        kind: ProviderKind,
        secret: Option<SecretToken>,
        base_url: Option<String>,
    ) -> Result<KeySummary, CoreError> {
        self.require(subject, owner, true).await?;
        let scope = owner.scope_of(subject);
        let stored = self
            .keys
            .list(subject.organization_id, &scope, Some(kind))
            .await?
            .into_iter()
            .next();
        let (secret, preview) = match (secret, &stored) {
            (Some(secret), _) => {
                let preview = preview_of(&secret);
                (secret, preview)
            }
            (None, Some(stored)) => (stored.secret.clone(), stored.preview.clone()),
            (None, None) => (SecretToken::new(""), String::new()),
        };
        let base_url = validated(owner, kind, &secret, base_url)?;
        let existed = stored.is_some();
        let key = match stored {
            Some(stored) => ProviderKey {
                secret,
                base_url,
                preview,
                updated_at: Utc::now(),
                ..stored
            },
            None => ProviderKey {
                id: ProviderKeyId::new(),
                organization_id: subject.organization_id,
                scope,
                kind,
                label: String::new(),
                secret,
                base_url,
                preview,
                priority: KeyPriority::default(),
                enabled: true,
                cooldown_until: None,
                last_used_at: None,
                created_by: subject.id.clone(),
                updated_at: Utc::now(),
            },
        };
        if existed {
            self.keys.update(&key).await?;
        } else {
            self.keys.insert(&key).await?;
        }
        Ok(KeySummary::from(&key))
    }

    async fn owned(
        &mut self,
        subject: &Subject,
        owner: KeyOwner,
        id: ProviderKeyId,
    ) -> Result<ProviderKey, CoreError> {
        self.keys
            .find(subject.organization_id, id)
            .await?
            .filter(|key| key.scope == owner.scope_of(subject))
            .ok_or(CoreError::NotFound)
    }

    async fn require(
        &self,
        subject: &Subject,
        owner: KeyOwner,
        write: bool,
    ) -> Result<(), CoreError> {
        let (action, kind) = match (owner, write) {
            (KeyOwner::Organization, false) => (Action::ProviderRead, ResourceKind::Provider),
            (KeyOwner::Organization, true) => (Action::ProviderManage, ResourceKind::Provider),
            (KeyOwner::Member, _) => (Action::UserProviderManage, ResourceKind::UserProvider),
        };
        require(
            self.authorizer,
            AccessRequest::new(subject.clone(), action, kind, None),
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use matos_common::OrganizationId;

    use super::*;
    use crate::domain::{authorization::Decision, provider::memory::MemoryKeys};

    struct Allow;

    impl Authorizer for Allow {
        async fn evaluate(&self, _: &AccessRequest) -> Result<Decision, CoreError> {
            Ok(Decision::Allow)
        }
    }

    fn subject(id: &str, organization_id: OrganizationId) -> Subject {
        Subject {
            id: id.into(),
            organization_id,
            actor: None,
            is_admin: true,
        }
    }

    fn add(subject: &Subject, owner: KeyOwner, label: &str, priority: i64, secret: &str) -> AddKey {
        AddKey {
            subject: subject.clone(),
            owner,
            kind: ProviderKind::Anthropic,
            label: label.into(),
            secret: SecretToken::new(secret),
            base_url: None,
            priority: KeyPriority::try_from(priority).unwrap(),
        }
    }

    fn service(memory: &MemoryKeys) -> KeyService<'static, MemoryKeys, Allow> {
        KeyService::new(memory.clone(), &Allow)
    }

    #[tokio::test]
    async fn two_keys_of_a_provider_list_with_a_preview_and_no_secret() {
        let memory = MemoryKeys::default();
        let admin = subject("admin", OrganizationId::new());
        let first = service(&memory)
            .add(add(
                &admin,
                KeyOwner::Organization,
                "main",
                0,
                "sk-ant-api03-aaaaaaaa1111",
            ))
            .await
            .unwrap();
        service(&memory)
            .add(add(
                &admin,
                KeyOwner::Organization,
                "spare",
                5,
                "sk-ant-api03-bbbbbbbb2222",
            ))
            .await
            .unwrap();
        let groups = service(&memory)
            .list(&admin, KeyOwner::Organization)
            .await
            .unwrap();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].kind, ProviderKind::Anthropic);
        assert_eq!(groups[0].keys.len(), 2);
        assert_eq!(groups[0].keys[0].id, first.id);
        assert_eq!(groups[0].keys[0].preview, "…1111");
        assert_eq!(groups[0].keys[1].preview, "…2222");
        assert!(!format!("{groups:?}").contains("aaaaaaaa"));
    }

    #[tokio::test]
    async fn a_member_never_reaches_another_members_or_the_organizations_keys() {
        let memory = MemoryKeys::default();
        let organization = OrganizationId::new();
        let (alice, bob, admin) = (
            subject("alice", organization),
            subject("bob", organization),
            subject("admin", organization),
        );
        let mine = service(&memory)
            .add(add(
                &alice,
                KeyOwner::Member,
                "mine",
                0,
                "sk-ant-api03-aaaaaaaa1111",
            ))
            .await
            .unwrap();
        let org = service(&memory)
            .add(add(
                &admin,
                KeyOwner::Organization,
                "org",
                0,
                "sk-ant-api03-cccccccc3333",
            ))
            .await
            .unwrap();
        assert!(
            service(&memory)
                .list(&bob, KeyOwner::Member)
                .await
                .unwrap()
                .is_empty()
        );
        for (who, owner, id) in [
            (&bob, KeyOwner::Member, mine.id),
            (&alice, KeyOwner::Member, org.id),
            (&alice, KeyOwner::Organization, mine.id),
        ] {
            assert!(matches!(
                service(&memory).delete(who, owner, id).await,
                Err(CoreError::NotFound)
            ));
            assert!(matches!(
                service(&memory).access(who, owner, id).await,
                Err(CoreError::NotFound)
            ));
        }
    }

    #[tokio::test]
    async fn a_change_renames_reprioritises_and_disables_but_never_touches_the_secret() {
        let memory = MemoryKeys::default();
        let admin = subject("admin", OrganizationId::new());
        let key = service(&memory)
            .add(add(
                &admin,
                KeyOwner::Organization,
                "main",
                0,
                "sk-ant-api03-aaaaaaaa1111",
            ))
            .await
            .unwrap();
        let changed = service(&memory)
            .change(ChangeKey {
                subject: admin.clone(),
                owner: KeyOwner::Organization,
                id: key.id,
                label: Some(" backup ".into()),
                priority: Some(KeyPriority::try_from(40).unwrap()),
                enabled: Some(false),
            })
            .await
            .unwrap();
        assert_eq!(changed.label, "backup");
        assert_eq!(changed.priority.get(), 40);
        assert!(!changed.enabled);
        let access = service(&memory)
            .access(&admin, KeyOwner::Organization, key.id)
            .await
            .unwrap();
        assert_eq!(access.secret.expose(), "sk-ant-api03-aaaaaaaa1111");
        assert_eq!(access.key, Some(key.id));
    }

    #[tokio::test]
    async fn a_label_is_bounded_and_a_hosted_provider_needs_a_secret() {
        let memory = MemoryKeys::default();
        let admin = subject("admin", OrganizationId::new());
        let long = "x".repeat(LABEL_MAX_CHARS + 1);
        assert!(matches!(
            service(&memory)
                .add(add(&admin, KeyOwner::Organization, &long, 0, "sk"))
                .await,
            Err(CoreError::Invalid(_))
        ));
        assert!(matches!(
            service(&memory)
                .add(add(&admin, KeyOwner::Organization, "", 0, " "))
                .await,
            Err(CoreError::Invalid(_))
        ));
    }

    #[tokio::test]
    async fn the_routing_strategy_is_per_scope_and_provider() {
        let memory = MemoryKeys::default();
        let admin = subject("admin", OrganizationId::new());
        service(&memory)
            .add(add(
                &admin,
                KeyOwner::Organization,
                "a",
                0,
                "sk-ant-api03-aaaaaaaa1111",
            ))
            .await
            .unwrap();
        service(&memory)
            .set_strategy(
                &admin,
                KeyOwner::Organization,
                ProviderKind::Anthropic,
                RoutingStrategy::RoundRobin,
            )
            .await
            .unwrap();
        let groups = service(&memory)
            .list(&admin, KeyOwner::Organization)
            .await
            .unwrap();
        assert_eq!(groups[0].strategy, RoutingStrategy::RoundRobin);
    }

    #[tokio::test]
    async fn putting_a_provider_twice_keeps_one_key_and_without_a_secret_keeps_it() {
        let memory = MemoryKeys::default();
        let admin = subject("admin", OrganizationId::new());
        let first = service(&memory)
            .put_primary(
                &admin,
                KeyOwner::Organization,
                ProviderKind::Anthropic,
                Some(SecretToken::new("sk-ant-api03-aaaaaaaa1111")),
                None,
            )
            .await
            .unwrap();
        let second = service(&memory)
            .put_primary(
                &admin,
                KeyOwner::Organization,
                ProviderKind::Anthropic,
                None,
                None,
            )
            .await
            .unwrap();
        assert_eq!(first.id, second.id);
        assert_eq!(second.preview, "…1111");
        assert_eq!(memory.keys.lock().unwrap().len(), 1);
    }
}
