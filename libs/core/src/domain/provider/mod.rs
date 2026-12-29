pub mod effort;
pub mod keys;
#[cfg(test)]
pub(crate) mod memory;
pub mod ports;
pub mod price;
pub mod service;

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId, ProviderKeyId, UnavailableReason};
use serde::{Deserialize, Serialize};

use self::effort::Effort;
use crate::domain::{agent::SecretToken, execution::ExecutorModel};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Anthropic,
    Mistral,
    #[serde(rename = "openai")]
    OpenAi,
    Google,
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    Extractor,
    Judge,
    Writer,
    Embeddings,
    Transcriber,
    Reader,
    Captain,
    Integrator,
    Router,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ModelRef {
    pub provider: ProviderKind,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<ProviderKeyId>,
}

impl ModelRef {
    pub fn is_same_model(&self, other: &Self) -> bool {
        self.provider == other.provider && self.model == other.model
    }
}

/// Which model serves each agent role. Written into a run when it is queued,
/// so a configuration change never affects a run already waiting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelAssignments {
    pub extractor: ModelRef,
    pub judge: ModelRef,
    pub writer: ModelRef,
    pub embeddings: ModelRef,
    #[serde(default)]
    pub transcriber: Option<ModelRef>,
    #[serde(default)]
    pub reader: Option<ModelRef>,
    #[serde(default)]
    pub captain: Option<ModelRef>,
    #[serde(default)]
    pub integrator: Option<ModelRef>,
    #[serde(default)]
    pub router: Option<ModelRef>,
    /// Always an Anthropic model; runs queued before it existed take the default.
    #[serde(default)]
    pub executor: ExecutorModel,
    /// Models to try, in order, when every key of a role's provider is paused
    /// or failing. Chat roles only.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub fallbacks: HashMap<AgentRole, Vec<ModelRef>>,
}

pub const MAX_FALLBACKS: usize = 3;

/// Priority of a key, from 0 (tried first) to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct KeyPriority(u8);

impl KeyPriority {
    pub const MAX: i64 = 100;

    pub fn get(self) -> u8 {
        self.0
    }
}

impl TryFrom<i64> for KeyPriority {
    type Error = CoreError;

    fn try_from(value: i64) -> Result<Self, Self::Error> {
        u8::try_from(value)
            .ok()
            .filter(|priority| i64::from(*priority) <= Self::MAX)
            .map(Self)
            .ok_or_else(|| CoreError::Invalid("priority must be between 0 and 100".into()))
    }
}

/// Whose key it is: the organization's or one member's.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum KeyScope {
    Organization,
    Member { subject: String },
}

/// How a scope picks among keys of equal priority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RoutingStrategy {
    #[default]
    Priority,
    RoundRobin,
    MostRemaining,
    Sticky,
}

impl RoutingStrategy {
    pub const ALL: [RoutingStrategy; 4] = [
        Self::Priority,
        Self::RoundRobin,
        Self::MostRemaining,
        Self::Sticky,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Priority => "priority",
            Self::RoundRobin => "round_robin",
            Self::MostRemaining => "most_remaining",
            Self::Sticky => "sticky",
        }
    }
}

impl TryFrom<&str> for RoutingStrategy {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|strategy| strategy.as_str() == value)
            .ok_or_else(|| CoreError::Invalid(format!("unknown routing strategy {value}")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAuth {
    ApiKey,
    Subscription,
}

pub const TOKEN_ONLY_MESSAGE: &str = "Anthropic n'est relié que par un jeton Claude Code, qui sert seulement les tâches liées à un dépôt : ajoute une clé API Anthropic, ou choisis un modèle d'un autre fournisseur.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyUse {
    Direct,
    Harness,
}

impl KeyUse {
    pub fn accepts(self, auth: KeyAuth) -> bool {
        match self {
            Self::Harness => true,
            Self::Direct => auth == KeyAuth::ApiKey,
        }
    }
}

const ACCOUNT_MESSAGE: &str = "Le compte choisi pour cette étape n'est plus utilisable : il est supprimé, désactivé, ou personnel à une autre personne. Choisis-en un autre dans Modèles.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyQuery {
    pub kind: ProviderKind,
    pub pinned: Option<ProviderKeyId>,
    pub key_use: KeyUse,
}

impl KeyQuery {
    pub fn any(kind: ProviderKind, key_use: KeyUse) -> Self {
        Self {
            kind,
            pinned: None,
            key_use,
        }
    }
}

impl From<&ModelRef> for KeyQuery {
    fn from(model: &ModelRef) -> Self {
        Self {
            kind: model.provider,
            pinned: model.key,
            key_use: KeyUse::Direct,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyRefusal {
    TokenOnly,
    AccountUnusable,
}

impl KeyRefusal {
    pub fn message(self) -> &'static str {
        match self {
            Self::TokenOnly => TOKEN_ONLY_MESSAGE,
            Self::AccountUnusable => ACCOUNT_MESSAGE,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoTarget {
    NotConfigured,
    Refused(KeyRefusal),
}

/// One secret of a provider in one scope. The secret never leaves the
/// backend: the API only ever shows `preview`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderKey {
    pub id: ProviderKeyId,
    pub organization_id: OrganizationId,
    pub scope: KeyScope,
    pub kind: ProviderKind,
    pub label: String,
    pub secret: SecretToken,
    /// Required for `OpenAiCompatible`, ignored otherwise.
    pub base_url: Option<String>,
    pub preview: String,
    pub priority: KeyPriority,
    pub enabled: bool,
    pub cooldown_until: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
}

/// A key as the API shows it: no secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySummary {
    pub id: ProviderKeyId,
    pub organization_id: OrganizationId,
    pub scope: KeyScope,
    pub kind: ProviderKind,
    pub auth: KeyAuth,
    pub label: String,
    pub base_url: Option<String>,
    pub preview: String,
    pub priority: KeyPriority,
    pub enabled: bool,
    pub cooldown_until: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
}

/// What an adapter needs to call a provider on an organization's behalf.
/// `key` is `None` for the worker's own default endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderAccess {
    pub key: Option<ProviderKeyId>,
    pub kind: ProviderKind,
    pub secret: SecretToken,
    pub base_url: Option<String>,
}

/// The model of a role and how to reach it. `access` is `None` for the
/// worker's own default endpoint (environment configuration); `fallbacks`
/// are the next keys to try, in order, when `access` is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelTarget {
    pub model: ModelRef,
    pub access: Option<ProviderAccess>,
    pub fallbacks: Vec<ProviderAccess>,
    pub effort: Option<Effort>,
}

/// A key a step set aside, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkippedKey {
    pub key: ProviderKeyId,
    pub reason: UnavailableReason,
}

impl ProviderKey {
    pub fn name(&self) -> String {
        match self.label.trim() {
            "" => format!("…{}", self.preview.trim_start_matches('…')),
            label => label.to_owned(),
        }
    }

    pub fn opens_for(&self, initiated_by: Option<&str>) -> bool {
        match &self.scope {
            KeyScope::Organization => true,
            KeyScope::Member { subject } => Some(subject.as_str()) == initiated_by,
        }
    }

    pub fn paused_at(&self, now: DateTime<Utc>) -> bool {
        self.cooldown_until.is_some_and(|until| until > now)
    }

    pub fn auth(&self) -> KeyAuth {
        match (self.kind, AnthropicAuth::of(self.secret.expose())) {
            (ProviderKind::Anthropic, AnthropicAuth::OAuthToken) => KeyAuth::Subscription,
            _ => KeyAuth::ApiKey,
        }
    }
}

impl From<&ProviderKey> for KeySummary {
    fn from(key: &ProviderKey) -> Self {
        Self {
            id: key.id,
            organization_id: key.organization_id,
            scope: key.scope.clone(),
            kind: key.kind,
            auth: key.auth(),
            label: key.label.clone(),
            base_url: key.base_url.clone(),
            preview: key.preview.clone(),
            priority: key.priority,
            enabled: key.enabled,
            cooldown_until: key.cooldown_until,
            last_used_at: key.last_used_at,
            created_by: key.created_by.clone(),
            updated_at: key.updated_at,
        }
    }
}

impl From<ProviderKey> for ProviderAccess {
    fn from(key: ProviderKey) -> Self {
        Self {
            key: Some(key.id),
            kind: key.kind,
            secret: key.secret,
            base_url: key.base_url,
        }
    }
}

fn ordered(
    keys: &[ProviderKey],
    strategy: RoutingStrategy,
    now: DateTime<Utc>,
) -> Vec<&ProviderKey> {
    let mut ready: Vec<&ProviderKey> = keys
        .iter()
        .filter(|key| key.enabled && key.cooldown_until.is_none_or(|until| until <= now))
        .collect();
    match strategy {
        RoutingStrategy::Priority => ready.sort_by_key(|key| (key.priority, key.id.0)),
        RoutingStrategy::RoundRobin => {
            ready.sort_by_key(|key| (key.priority, key.last_used_at, key.id.0));
        }
        RoutingStrategy::MostRemaining => {
            ready.sort_by_key(|key| (key.last_used_at, key.priority, key.id.0));
        }
        RoutingStrategy::Sticky => {
            ready.sort_by_key(|key| (key.priority, key.id.0));
            let last = ready
                .iter()
                .enumerate()
                .filter(|(_, key)| key.last_used_at.is_some())
                .max_by_key(|(_, key)| key.last_used_at)
                .map(|(index, _)| index);
            if let Some(index) = last {
                ready[..=index].rotate_right(1);
            }
        }
    }
    ready
}

/// The keys to try for one call, in order: the member's before the
/// organization's, each scope by priority and its strategy, without disabled
/// keys or keys paused at `now`. When every enabled key is paused, the one
/// whose pause ends first is the only candidate.
pub fn candidates(
    member: Vec<ProviderKey>,
    member_strategy: RoutingStrategy,
    organization: Vec<ProviderKey>,
    organization_strategy: RoutingStrategy,
    now: DateTime<Utc>,
) -> Vec<ProviderAccess> {
    let mut chosen = ordered(&member, member_strategy, now);
    chosen.extend(ordered(&organization, organization_strategy, now));
    if chosen.is_empty() {
        chosen = member
            .iter()
            .chain(&organization)
            .filter(|key| key.enabled)
            .min_by_key(|key| key.cooldown_until)
            .into_iter()
            .collect();
    }
    chosen
        .into_iter()
        .cloned()
        .map(ProviderAccess::from)
        .collect()
}

/// Whether the keys exist and every enabled one is paused at `now`.
pub fn all_paused(
    member: &[ProviderKey],
    organization: &[ProviderKey],
    now: DateTime<Utc>,
) -> bool {
    let mut enabled = member.iter().chain(organization).filter(|key| key.enabled);
    let mut any = false;
    enabled.all(|key| {
        any = true;
        key.cooldown_until.is_some_and(|until| until > now)
    }) && any
}

impl ProviderKind {
    pub const ALL: [ProviderKind; 5] = [
        Self::Anthropic,
        Self::Mistral,
        Self::OpenAi,
        Self::Google,
        Self::OpenAiCompatible,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Anthropic => "anthropic",
            Self::Mistral => "mistral",
            Self::OpenAi => "openai",
            Self::Google => "google",
            Self::OpenAiCompatible => "openai_compatible",
        }
    }
}

impl TryFrom<&str> for ProviderKind {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.as_str() == value)
            .ok_or_else(|| CoreError::Invalid(format!("unknown provider {value}")))
    }
}

impl AgentRole {
    pub const ALL: [AgentRole; 9] = [
        Self::Extractor,
        Self::Judge,
        Self::Writer,
        Self::Embeddings,
        Self::Transcriber,
        Self::Reader,
        Self::Captain,
        Self::Integrator,
        Self::Router,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Extractor => "extractor",
            Self::Judge => "judge",
            Self::Writer => "writer",
            Self::Embeddings => "embeddings",
            Self::Transcriber => "transcriber",
            Self::Reader => "reader",
            Self::Captain => "captain",
            Self::Integrator => "integrator",
            Self::Router => "router",
        }
    }
}

impl ModelAssignments {
    pub fn for_role(&self, role: AgentRole) -> Option<&ModelRef> {
        match role {
            AgentRole::Extractor => Some(&self.extractor),
            AgentRole::Judge => Some(&self.judge),
            AgentRole::Writer => Some(&self.writer),
            AgentRole::Embeddings => Some(&self.embeddings),
            AgentRole::Transcriber => self.transcriber.as_ref(),
            AgentRole::Reader => self.reader.as_ref(),
            AgentRole::Captain => self.captain.as_ref().or(Some(&self.writer)),
            AgentRole::Integrator => self.integrator.as_ref().or(Some(&self.writer)),
            AgentRole::Router => self.router.as_ref(),
        }
    }

    pub fn require_role(&self, role: AgentRole) -> Result<&ModelRef, CoreError> {
        self.for_role(role)
            .ok_or_else(|| CoreError::Invalid(format!("no model is assigned to {}", role.as_str())))
    }

    pub fn fallbacks_for(&self, role: AgentRole) -> &[ModelRef] {
        self.fallbacks.get(&role).map_or(&[], Vec::as_slice)
    }

    pub fn models_of(&self, role: AgentRole) -> impl Iterator<Item = &ModelRef> {
        self.for_role(role)
            .into_iter()
            .chain(self.fallbacks_for(role))
    }

    pub fn check_fallbacks(&self) -> Result<(), CoreError> {
        for (role, chain) in &self.fallbacks {
            if matches!(
                role,
                AgentRole::Embeddings | AgentRole::Transcriber | AgentRole::Reader
            ) {
                return Err(CoreError::Invalid(format!(
                    "the {} role has no fallback models",
                    role.as_str()
                )));
            }
            if chain.len() > MAX_FALLBACKS {
                return Err(CoreError::Invalid(format!(
                    "at most {MAX_FALLBACKS} fallback models per role"
                )));
            }
            let primary = self.for_role(*role);
            for (index, model) in chain.iter().enumerate() {
                if primary == Some(model) || chain[..index].contains(model) {
                    return Err(CoreError::Invalid(format!(
                        "{} is already in the chain of the {} role",
                        model.model,
                        role.as_str()
                    )));
                }
            }
        }
        Ok(())
    }

    pub fn check_transcriber(&self) -> Result<(), CoreError> {
        match &self.transcriber {
            Some(chosen) if chosen.provider == ProviderKind::Anthropic => Err(CoreError::Invalid(
                "anthropic offers no transcription model".into(),
            )),
            _ => Ok(()),
        }
    }

    pub fn check_reader(&self) -> Result<(), CoreError> {
        match &self.reader {
            Some(chosen) if chosen.provider != ProviderKind::Mistral => Err(CoreError::Invalid(
                "only mistral offers a document reader".into(),
            )),
            _ => Ok(()),
        }
    }

    /// Every role on the worker's default OpenAI-compatible endpoint.
    pub fn defaults(chat_model: &str, embedding_model: &str) -> Self {
        let chat = ModelRef {
            provider: ProviderKind::OpenAiCompatible,
            model: chat_model.to_owned(),
            key: None,
        };
        Self {
            extractor: chat.clone(),
            judge: chat.clone(),
            writer: chat,
            embeddings: ModelRef {
                provider: ProviderKind::OpenAiCompatible,
                model: embedding_model.to_owned(),
                key: None,
            },
            transcriber: None,
            reader: None,
            captain: None,
            integrator: None,
            router: None,
            executor: ExecutorModel::default(),
            fallbacks: HashMap::new(),
        }
    }
}

pub fn is_model_id(value: &str) -> bool {
    let mut chars = value.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '/' | '-'))
}

/// The model an agent names: `provider:model`, a `claude*` name on Anthropic,
/// any other id on `default_kind`. `None` for an empty or display-name value.
pub fn model_ref_of(model: &str, default_kind: ProviderKind) -> Option<ModelRef> {
    let model = model.trim();
    if model.is_empty() {
        return None;
    }
    if !is_model_id(model) {
        tracing::warn!(model, "the agent's model is not a model id, it is ignored");
        return None;
    }
    if let Some((provider, name)) = model.split_once(':')
        && let Ok(provider) = ProviderKind::try_from(provider)
        && !name.is_empty()
    {
        return Some(ModelRef {
            provider,
            model: name.to_owned(),
            key: None,
        });
    }
    let provider = if model.starts_with("claude") {
        ProviderKind::Anthropic
    } else {
        default_kind
    };
    Some(ModelRef {
        provider,
        model: model.to_owned(),
        key: None,
    })
}

/// `sk-…a1b2`: enough to recognise a key, never enough to use it.
/// How an Anthropic credential authenticates, told apart by its prefix: an
/// OAuth token as a bearer with the OAuth beta, an API key as `x-api-key`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnthropicAuth {
    ApiKey,
    OAuthToken,
}

impl AnthropicAuth {
    pub const OAUTH_BETA: &'static str = "oauth-2025-04-20";
    const OAUTH_PREFIX: &'static str = "sk-ant-oat";

    pub fn of(secret: &str) -> Self {
        if secret.starts_with(Self::OAUTH_PREFIX) {
            Self::OAuthToken
        } else {
            Self::ApiKey
        }
    }
}

pub fn preview(secret: &str) -> String {
    let tail: String = secret
        .chars()
        .rev()
        .take(4)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if secret.chars().count() <= 8 {
        return "…".to_owned();
    }
    format!("…{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(label: &str, scope: KeyScope, priority: i64) -> ProviderKey {
        ProviderKey {
            id: ProviderKeyId::new(),
            organization_id: OrganizationId::new(),
            scope,
            kind: ProviderKind::Anthropic,
            label: label.into(),
            secret: SecretToken::new(label),
            base_url: None,
            preview: String::new(),
            priority: KeyPriority::try_from(priority).unwrap(),
            enabled: true,
            cooldown_until: None,
            last_used_at: None,
            created_by: "admin".into(),
            updated_at: Utc::now(),
        }
    }

    fn member_key(label: &str, priority: i64) -> ProviderKey {
        key(
            label,
            KeyScope::Member {
                subject: "alice".into(),
            },
            priority,
        )
    }

    fn org_key(label: &str, priority: i64) -> ProviderKey {
        key(label, KeyScope::Organization, priority)
    }

    fn secrets(list: &[ProviderAccess]) -> Vec<&str> {
        list.iter().map(|access| access.secret.expose()).collect()
    }

    #[test]
    fn a_priority_is_between_zero_and_one_hundred() {
        assert_eq!(KeyPriority::try_from(0).unwrap().get(), 0);
        assert_eq!(KeyPriority::try_from(100).unwrap().get(), 100);
        for refused in [-1, 101, 256, i64::MAX] {
            assert!(KeyPriority::try_from(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn strategies_round_trip_through_text() {
        for strategy in RoutingStrategy::ALL {
            assert_eq!(
                RoutingStrategy::try_from(strategy.as_str()).unwrap(),
                strategy
            );
        }
        assert!(RoutingStrategy::try_from("random").is_err());
    }

    #[test]
    fn member_keys_come_first_then_priority_ascending_without_disabled_or_paused() {
        let now = Utc::now();
        let mut off = member_key("m-off", 0);
        off.enabled = false;
        let mut paused = org_key("o-paused", 0);
        paused.cooldown_until = Some(now + chrono::Duration::seconds(30));
        let mut elapsed = org_key("o-elapsed", 5);
        elapsed.cooldown_until = Some(now - chrono::Duration::seconds(1));
        let list = candidates(
            vec![member_key("m-9", 9), member_key("m-1", 1), off],
            RoutingStrategy::Priority,
            vec![org_key("o-2", 2), paused, elapsed, org_key("o-0", 0)],
            RoutingStrategy::Priority,
            now,
        );
        assert_eq!(secrets(&list), ["m-1", "m-9", "o-0", "o-2", "o-elapsed"]);
        assert!(list.iter().all(|access| access.key.is_some()));
    }

    #[test]
    fn a_setup_token_is_a_subscription_and_only_at_anthropic() {
        let mut key = org_key("sk-ant-oat01-abc", 0);
        assert_eq!(KeySummary::from(&key).auth, KeyAuth::Subscription);
        key.kind = ProviderKind::Mistral;
        assert_eq!(key.auth(), KeyAuth::ApiKey);
        assert_eq!(org_key("sk-ant-api03-abc", 0).auth(), KeyAuth::ApiKey);
    }

    #[test]
    fn round_robin_puts_the_least_recently_used_first_at_equal_priority() {
        let now = Utc::now();
        let mut recent = org_key("recent", 0);
        recent.last_used_at = Some(now - chrono::Duration::seconds(5));
        let mut old = org_key("old", 0);
        old.last_used_at = Some(now - chrono::Duration::seconds(500));
        let never = org_key("never", 0);
        let lower = org_key("lower", 1);
        let list = candidates(
            Vec::new(),
            RoutingStrategy::Priority,
            vec![recent, lower, old, never],
            RoutingStrategy::RoundRobin,
            now,
        );
        assert_eq!(secrets(&list), ["never", "old", "recent", "lower"]);
    }

    #[test]
    fn most_remaining_puts_the_least_recently_used_first_whatever_its_priority() {
        let now = Utc::now();
        let mut busy = org_key("busy", 0);
        busy.last_used_at = Some(now - chrono::Duration::seconds(5));
        let mut idle = org_key("idle", 3);
        idle.last_used_at = Some(now - chrono::Duration::seconds(900));
        let never = org_key("never", 9);
        let mut paused = org_key("paused", 0);
        paused.cooldown_until = Some(now + chrono::Duration::seconds(30));
        let list = candidates(
            Vec::new(),
            RoutingStrategy::Priority,
            vec![busy, idle, paused, never],
            RoutingStrategy::MostRemaining,
            now,
        );
        assert_eq!(secrets(&list), ["never", "idle", "busy"]);
    }

    #[test]
    fn sticky_keeps_the_last_used_key_first_until_it_is_paused() {
        let now = Utc::now();
        let first = org_key("first", 0);
        let mut current = org_key("current", 2);
        current.last_used_at = Some(now - chrono::Duration::seconds(10));
        let mut older = org_key("older", 1);
        older.last_used_at = Some(now - chrono::Duration::seconds(600));
        let keys = vec![first, current.clone(), older];
        let sticky = |keys: Vec<ProviderKey>| {
            candidates(
                Vec::new(),
                RoutingStrategy::Priority,
                keys,
                RoutingStrategy::Sticky,
                now,
            )
        };
        assert_eq!(
            secrets(&sticky(keys.clone())),
            ["current", "first", "older"]
        );
        let mut failed = current;
        failed.cooldown_until = Some(now + chrono::Duration::seconds(60));
        let keys = vec![keys[0].clone(), failed, keys[2].clone()];
        assert_eq!(secrets(&sticky(keys)), ["older", "first"]);
    }

    #[test]
    fn sticky_without_any_use_follows_the_priority() {
        let list = candidates(
            Vec::new(),
            RoutingStrategy::Priority,
            vec![org_key("b", 1), org_key("a", 0)],
            RoutingStrategy::Sticky,
            Utc::now(),
        );
        assert_eq!(secrets(&list), ["a", "b"]);
    }

    #[test]
    fn equal_priority_in_priority_mode_keeps_creation_order() {
        let first = org_key("first", 0);
        let second = org_key("second", 0);
        let mut used = first.clone();
        used.last_used_at = Some(Utc::now());
        let list = candidates(
            Vec::new(),
            RoutingStrategy::Priority,
            vec![second, used],
            RoutingStrategy::Priority,
            Utc::now(),
        );
        assert_eq!(secrets(&list), ["first", "second"]);
    }

    #[test]
    fn when_every_key_is_paused_the_one_ending_first_is_the_only_candidate() {
        let now = Utc::now();
        let pause = |mut key: ProviderKey, seconds: i64| {
            key.cooldown_until = Some(now + chrono::Duration::seconds(seconds));
            key
        };
        let mut off = org_key("off", 0);
        off.enabled = false;
        let list = candidates(
            vec![pause(member_key("m-later", 0), 90)],
            RoutingStrategy::Priority,
            vec![
                pause(org_key("o-soon", 0), 10),
                pause(org_key("o-mid", 0), 40),
                off,
            ],
            RoutingStrategy::Priority,
            now,
        );
        assert_eq!(secrets(&list), ["o-soon"]);
    }

    #[test]
    fn no_enabled_key_means_no_candidate() {
        let mut off = member_key("off", 0);
        off.enabled = false;
        let list = candidates(
            vec![off],
            RoutingStrategy::Priority,
            Vec::new(),
            RoutingStrategy::Priority,
            Utc::now(),
        );
        assert!(list.is_empty());
    }

    #[test]
    fn an_anthropic_credential_is_told_apart_by_its_prefix() {
        assert_eq!(
            AnthropicAuth::of("sk-ant-oat01-abc"),
            AnthropicAuth::OAuthToken
        );
        assert_eq!(AnthropicAuth::of("sk-ant-api03-abc"), AnthropicAuth::ApiKey);
        assert_eq!(AnthropicAuth::of(""), AnthropicAuth::ApiKey);
    }

    #[test]
    fn kinds_round_trip_through_text() {
        for kind in ProviderKind::ALL {
            assert_eq!(ProviderKind::try_from(kind.as_str()).unwrap(), kind);
        }
        assert!(ProviderKind::try_from("open_ai").is_err());
    }

    #[test]
    fn kinds_serialize_as_their_text_form() {
        for kind in ProviderKind::ALL {
            assert_eq!(
                serde_json::to_value(kind).unwrap(),
                serde_json::Value::String(kind.as_str().to_owned())
            );
        }
    }

    #[test]
    fn assignments_stored_without_an_executor_take_the_default() {
        let mut stored = serde_json::to_value(ModelAssignments::defaults("chat", "embed")).unwrap();
        stored.as_object_mut().unwrap().remove("executor");
        let assignments: ModelAssignments = serde_json::from_value(stored).unwrap();
        assert_eq!(assignments.executor, ExecutorModel::default());
    }

    #[test]
    fn assignments_stored_before_the_transcriber_existed_still_load() {
        let mut stored = serde_json::to_value(ModelAssignments::defaults("chat", "embed")).unwrap();
        stored.as_object_mut().unwrap().remove("transcriber");
        let assignments: ModelAssignments = serde_json::from_value(stored).unwrap();
        assert_eq!(assignments.transcriber, None);
        assert_eq!(assignments.for_role(AgentRole::Transcriber), None);
        assert!(assignments.require_role(AgentRole::Transcriber).is_err());
        assert!(assignments.require_role(AgentRole::Judge).is_ok());
    }

    #[test]
    fn a_stored_transcriber_round_trips() {
        let mut assignments = ModelAssignments::defaults("chat", "embed");
        assignments.transcriber = Some(ModelRef {
            provider: ProviderKind::Mistral,
            model: "voxtral-mini-latest".into(),
            key: None,
        });
        let stored = serde_json::to_value(&assignments).unwrap();
        assert_eq!(stored["transcriber"]["model"], "voxtral-mini-latest");
        assert_eq!(
            serde_json::from_value::<ModelAssignments>(stored).unwrap(),
            assignments
        );
    }

    fn reader_assignment(provider: ProviderKind) -> ModelAssignments {
        let mut assignments = ModelAssignments::defaults("chat", "embed");
        assignments.reader = Some(ModelRef {
            provider,
            model: "mistral-ocr-latest".into(),
            key: None,
        });
        assignments
    }

    #[test]
    fn a_fallback_chain_is_for_chat_roles_without_repeats_and_bounded() {
        let other = |name: &str| ModelRef {
            provider: ProviderKind::Mistral,
            model: name.into(),
            key: None,
        };
        let mut assignments = ModelAssignments::defaults("chat", "embed");
        assert_eq!(assignments.fallbacks_for(AgentRole::Writer), []);
        assignments
            .fallbacks
            .insert(AgentRole::Writer, vec![other("a"), other("b")]);
        assignments.check_fallbacks().unwrap();
        assert_eq!(assignments.fallbacks_for(AgentRole::Writer).len(), 2);

        let mut repeated = assignments.clone();
        repeated
            .fallbacks
            .insert(AgentRole::Writer, vec![other("a"), other("a")]);
        assert!(repeated.check_fallbacks().is_err());

        let mut primary = assignments.clone();
        primary
            .fallbacks
            .insert(AgentRole::Writer, vec![assignments.writer.clone()]);
        assert!(primary.check_fallbacks().is_err());

        let mut long = assignments.clone();
        long.fallbacks.insert(
            AgentRole::Judge,
            (0..=MAX_FALLBACKS).map(|n| other(&n.to_string())).collect(),
        );
        assert!(long.check_fallbacks().is_err());

        let mut embeddings = assignments;
        embeddings
            .fallbacks
            .insert(AgentRole::Embeddings, vec![other("a")]);
        assert!(embeddings.check_fallbacks().is_err());
    }

    #[test]
    fn assignments_without_fallbacks_stay_as_they_were_stored() {
        let stored = serde_json::to_value(ModelAssignments::defaults("chat", "embed")).unwrap();
        assert!(stored.get("fallbacks").is_none());
        let loaded: ModelAssignments = serde_json::from_value(stored).unwrap();
        assert!(loaded.fallbacks.is_empty());
    }

    #[test]
    fn assignments_stored_before_the_reader_existed_still_load() {
        let mut stored = serde_json::to_value(ModelAssignments::defaults("chat", "embed")).unwrap();
        stored.as_object_mut().unwrap().remove("reader");
        let assignments: ModelAssignments = serde_json::from_value(stored).unwrap();
        assert_eq!(assignments.reader, None);
        assert_eq!(assignments.for_role(AgentRole::Reader), None);
        assert!(assignments.require_role(AgentRole::Reader).is_err());
        assert_eq!(AgentRole::Reader.as_str(), "reader");
    }

    #[test]
    fn a_stored_reader_round_trips() {
        let assignments = reader_assignment(ProviderKind::Mistral);
        let stored = serde_json::to_value(&assignments).unwrap();
        assert_eq!(stored["reader"]["model"], "mistral-ocr-latest");
        assert_eq!(
            serde_json::from_value::<ModelAssignments>(stored).unwrap(),
            assignments
        );
    }

    #[test]
    fn only_mistral_may_read_documents() {
        reader_assignment(ProviderKind::Mistral)
            .check_reader()
            .unwrap();
        ModelAssignments::defaults("chat", "embed")
            .check_reader()
            .unwrap();
        for provider in [ProviderKind::Anthropic, ProviderKind::OpenAiCompatible] {
            assert!(matches!(
                reader_assignment(provider).check_reader(),
                Err(CoreError::Invalid(message)) if message.contains("only mistral")
            ));
        }
    }

    #[test]
    fn a_preview_shows_only_the_last_four_characters() {
        assert_eq!(preview("sk-ant-api03-abcdefghij1234"), "…1234");
        assert_eq!(preview("short"), "…");
    }

    #[test]
    fn defaults_put_every_role_on_the_local_endpoint() {
        let defaults = ModelAssignments::defaults("qwen2.5:7b-instruct", "bge-m3");
        assert_eq!(
            defaults.require_role(AgentRole::Writer).unwrap().model,
            "qwen2.5:7b-instruct"
        );
        assert_eq!(
            defaults.require_role(AgentRole::Embeddings).unwrap().model,
            "bge-m3"
        );
        assert!(
            AgentRole::ALL
                .iter()
                .filter(|role| {
                    !matches!(
                        role,
                        AgentRole::Transcriber | AgentRole::Reader | AgentRole::Router
                    )
                })
                .all(|role| matches!(
                    defaults.for_role(*role),
                    Some(model) if model.provider == ProviderKind::OpenAiCompatible
                ))
        );
        assert_eq!(defaults.for_role(AgentRole::Transcriber), None);
        assert_eq!(defaults.for_role(AgentRole::Reader), None);
        assert_eq!(defaults.for_role(AgentRole::Router), None);
    }

    #[test]
    fn assignments_stored_before_the_captain_existed_fall_back_to_the_writer() {
        let mut stored = serde_json::to_value(ModelAssignments::defaults("chat", "embed")).unwrap();
        stored.as_object_mut().unwrap().remove("captain");
        let assignments: ModelAssignments = serde_json::from_value(stored).unwrap();
        assert_eq!(assignments.captain, None);
        assert_eq!(
            assignments.for_role(AgentRole::Captain),
            Some(&assignments.writer)
        );
        assert_eq!(AgentRole::Captain.as_str(), "captain");
    }

    #[test]
    fn a_stored_captain_wins_over_the_writer_and_round_trips() {
        let mut assignments = ModelAssignments::defaults("chat", "embed");
        let chosen = ModelRef {
            provider: ProviderKind::Anthropic,
            model: "claude-sonnet-5-5".into(),
            key: None,
        };
        assignments.captain = Some(chosen.clone());
        assert_eq!(assignments.for_role(AgentRole::Captain), Some(&chosen));
        let stored = serde_json::to_value(&assignments).unwrap();
        assert_eq!(stored["captain"]["model"], "claude-sonnet-5-5");
        assert_eq!(
            serde_json::from_value::<ModelAssignments>(stored).unwrap(),
            assignments
        );
    }

    #[test]
    fn an_empty_agent_model_names_no_model() {
        assert_eq!(model_ref_of("  ", ProviderKind::OpenAiCompatible), None);
    }

    #[test]
    fn a_display_name_is_not_a_model_id() {
        let kind = ProviderKind::OpenAiCompatible;
        assert_eq!(model_ref_of("Claude Sonnet 5.5", kind), None);
        assert_eq!(model_ref_of("-x", kind), None);
        assert!(model_ref_of("gemini-3-flash-preview", kind).is_some());
    }

    #[test]
    fn a_provider_prefix_picks_the_provider() {
        let chosen = model_ref_of("anthropic:claude-sonnet-5-5", ProviderKind::Mistral).unwrap();
        assert_eq!(chosen.provider, ProviderKind::Anthropic);
        assert_eq!(chosen.model, "claude-sonnet-5-5");
    }

    #[test]
    fn a_claude_name_is_anthropic_and_any_other_stays_on_the_default_kind() {
        let kind = ProviderKind::OpenAiCompatible;
        assert_eq!(
            model_ref_of("claude-sonnet-5-5", kind).unwrap().provider,
            ProviderKind::Anthropic
        );
        let local = model_ref_of("qwen2.5:7b-instruct", kind).unwrap();
        assert_eq!(local.provider, kind);
        assert_eq!(local.model, "qwen2.5:7b-instruct");
    }
}
