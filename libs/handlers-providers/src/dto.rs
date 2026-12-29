use std::collections::BTreeMap;

use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_common::{CoreError, ProviderKeyId};
use matos_core::{
    application::ModelListing,
    domain::execution::ExecutorModel,
    domain::execution::harness::Harness,
    domain::provider::{
        AgentRole, KeyAuth, KeySummary, ModelAssignments, ModelRef, ProviderKind, RoutingStrategy,
        keys::ProviderGroup, ports::CatalogModel, price::ModelPrice,
    },
    domain::user_provider::{UserProviderGroup, UserProviderPreference},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub enum ProviderKindDto {
    #[serde(rename = "anthropic")]
    Anthropic,
    #[serde(rename = "mistral")]
    Mistral,
    #[serde(rename = "openai")]
    OpenAi,
    #[serde(rename = "google")]
    Google,
    #[serde(rename = "openai_compatible")]
    OpenAiCompatible,
}

impl From<ProviderKind> for ProviderKindDto {
    fn from(kind: ProviderKind) -> Self {
        match kind {
            ProviderKind::Anthropic => Self::Anthropic,
            ProviderKind::Mistral => Self::Mistral,
            ProviderKind::OpenAi => Self::OpenAi,
            ProviderKind::Google => Self::Google,
            ProviderKind::OpenAiCompatible => Self::OpenAiCompatible,
        }
    }
}

impl From<ProviderKindDto> for ProviderKind {
    fn from(kind: ProviderKindDto) -> Self {
        match kind {
            ProviderKindDto::Anthropic => Self::Anthropic,
            ProviderKindDto::Mistral => Self::Mistral,
            ProviderKindDto::OpenAi => Self::OpenAi,
            ProviderKindDto::Google => Self::Google,
            ProviderKindDto::OpenAiCompatible => Self::OpenAiCompatible,
        }
    }
}

impl std::fmt::Display for ProviderKindDto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(ProviderKind::from(*self).as_str())
    }
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/providers/{kind}/keys")]
pub struct ProviderKeysPath {
    pub kind: ProviderKindDto,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/providers/keys/{key_id}")]
pub struct ProviderKeyPath {
    pub key_id: ProviderKeyId,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/providers/keys/{key_id}/test")]
pub struct TestProviderKeyPath {
    pub key_id: ProviderKeyId,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/providers/{kind}/routing")]
pub struct ProviderRoutingPath {
    pub kind: ProviderKindDto,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/me/providers/{kind}/keys")]
pub struct UserProviderKeysPath {
    pub kind: ProviderKindDto,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/me/providers/keys/{key_id}")]
pub struct UserProviderKeyPath {
    pub key_id: ProviderKeyId,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/me/providers/keys/{key_id}/test")]
pub struct TestUserProviderKeyPath {
    pub key_id: ProviderKeyId,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/me/providers/{kind}/routing")]
pub struct UserProviderRoutingPath {
    pub kind: ProviderKindDto,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/me/providers/{kind}/preferences")]
pub struct UserProviderPreferencesPath {
    pub kind: ProviderKindDto,
}

/// How keys of equal priority are picked: `priority` keeps the order of the
/// ids, `round_robin` takes the least recently used first, `most_remaining`
/// the least recently used whatever the priority, `sticky` keeps the last
/// key that answered until it fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoutingStrategyDto {
    Priority,
    RoundRobin,
    MostRemaining,
    Sticky,
}

impl From<RoutingStrategy> for RoutingStrategyDto {
    fn from(strategy: RoutingStrategy) -> Self {
        match strategy {
            RoutingStrategy::Priority => Self::Priority,
            RoutingStrategy::RoundRobin => Self::RoundRobin,
            RoutingStrategy::MostRemaining => Self::MostRemaining,
            RoutingStrategy::Sticky => Self::Sticky,
        }
    }
}

impl From<RoutingStrategyDto> for RoutingStrategy {
    fn from(strategy: RoutingStrategyDto) -> Self {
        match strategy {
            RoutingStrategyDto::Priority => Self::Priority,
            RoutingStrategyDto::RoundRobin => Self::RoundRobin,
            RoutingStrategyDto::MostRemaining => Self::MostRemaining,
            RoutingStrategyDto::Sticky => Self::Sticky,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum KeyAuthDto {
    ApiKey,
    Subscription,
}

impl From<KeyAuth> for KeyAuthDto {
    fn from(auth: KeyAuth) -> Self {
        match auth {
            KeyAuth::ApiKey => Self::ApiKey,
            KeyAuth::Subscription => Self::Subscription,
        }
    }
}

/// A provider key. The secret itself is never part of any response.
#[derive(Debug, Serialize, ToSchema)]
pub struct KeyResponse {
    pub id: ProviderKeyId,
    pub kind: ProviderKindDto,
    pub auth: KeyAuthDto,
    pub label: String,
    pub base_url: Option<String>,
    /// The last four characters of the key.
    pub preview: String,
    /// From 0 (tried first) to 100.
    pub priority: u8,
    pub enabled: bool,
    /// The key is not chosen before this instant.
    pub cooldown_until: Option<DateTime<Utc>>,
    pub last_used_at: Option<DateTime<Utc>>,
    pub created_by: String,
    pub updated_at: DateTime<Utc>,
}

impl From<KeySummary> for KeyResponse {
    fn from(key: KeySummary) -> Self {
        Self {
            id: key.id,
            kind: key.kind.into(),
            auth: key.auth.into(),
            label: key.label,
            base_url: key.base_url,
            preview: key.preview,
            priority: key.priority.get(),
            enabled: key.enabled,
            cooldown_until: key.cooldown_until,
            last_used_at: key.last_used_at,
            created_by: key.created_by,
            updated_at: key.updated_at,
        }
    }
}

/// The organization's keys of one provider.
#[derive(Debug, Serialize, ToSchema)]
pub struct ProviderGroupResponse {
    pub kind: ProviderKindDto,
    pub strategy: RoutingStrategyDto,
    pub keys: Vec<KeyResponse>,
}

impl From<ProviderGroup> for ProviderGroupResponse {
    fn from(group: ProviderGroup) -> Self {
        Self {
            kind: group.kind.into(),
            strategy: group.strategy.into(),
            keys: group.keys.into_iter().map(KeyResponse::from).collect(),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProviderListResponse {
    pub providers: Vec<ProviderGroupResponse>,
}

/// A member's own keys of one provider and what they chose for it.
#[derive(Debug, Serialize, ToSchema)]
pub struct UserProviderGroupResponse {
    pub kind: ProviderKindDto,
    pub strategy: RoutingStrategyDto,
    pub keys: Vec<KeyResponse>,
    /// The model the caller's agent runs use when the agent names none; `null`
    /// until set with the preferences route.
    pub default_model: Option<String>,
    pub is_default: bool,
}

impl From<UserProviderGroup> for UserProviderGroupResponse {
    fn from(entry: UserProviderGroup) -> Self {
        let group = ProviderGroupResponse::from(entry.group);
        Self {
            kind: group.kind,
            strategy: group.strategy,
            keys: group.keys,
            is_default: entry
                .preference
                .as_ref()
                .is_some_and(|preference| preference.is_default),
            default_model: entry.preference.map(|preference| preference.default_model),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct UserProviderListResponse {
    pub providers: Vec<UserProviderGroupResponse>,
}

/// Neither `Debug` nor `Serialize`: the key must not end up in a log line.
#[derive(Deserialize, ToSchema)]
pub struct AddKeyRequest {
    /// Shown next to the key, at most 100 characters.
    #[serde(default)]
    pub label: String,
    /// Empty or absent only for an `openai_compatible` endpoint without a key.
    #[serde(default)]
    pub api_key: String,
    /// Required for `openai_compatible`, ignored otherwise.
    pub base_url: Option<String>,
    /// From 0 (tried first, the default) to 100.
    #[serde(default)]
    pub priority: i64,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateKeyRequest {
    pub label: Option<String>,
    /// From 0 (tried first) to 100.
    pub priority: Option<i64>,
    pub enabled: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RoutingRequest {
    pub strategy: RoutingStrategyDto,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PreferencesRequest {
    pub default_model: String,
    /// Makes this provider the caller's default. The first one is the default
    /// whatever is sent.
    pub is_default: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PreferencesResponse {
    pub kind: ProviderKindDto,
    pub default_model: String,
    pub is_default: bool,
}

impl From<UserProviderPreference> for PreferencesResponse {
    fn from(preference: UserProviderPreference) -> Self {
        Self {
            kind: preference.kind.into(),
            default_model: preference.default_model,
            is_default: preference.is_default,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TestKeyResponse {
    pub ok: bool,
    /// What the provider answered when it could not be reached, without the key.
    pub error: Option<String>,
    pub models: Vec<ModelResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CapabilitiesResponse {
    pub chat: bool,
    pub embeddings: bool,
    /// Whether the model can transcribe audio.
    pub transcription: bool,
    /// Whether the model can read a PDF (Mistral OCR).
    pub ocr: bool,
    /// Whether the provider announces that the model reads images; false when
    /// it does not say.
    pub image_input: bool,
    /// Whether the provider announces that the model reads PDF files; false
    /// when it does not say.
    pub pdf_input: bool,
}

/// Per million tokens, in millionths of the provider's currency unit.
#[derive(Debug, Serialize, ToSchema)]
pub struct PriceResponse {
    pub input_per_mtok_micros: Option<u64>,
    pub output_per_mtok_micros: Option<u64>,
    pub custom: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ModelResponse {
    pub provider: ProviderKindDto,
    pub id: String,
    pub display_name: String,
    pub capabilities: CapabilitiesResponse,
    pub context_window: Option<u64>,
    pub price: Option<PriceResponse>,
    /// The accounts that announce the model.
    pub key_ids: Vec<ProviderKeyId>,
}

impl From<CatalogModel> for ModelResponse {
    fn from(model: CatalogModel) -> Self {
        let priced = model.input_price_per_mtok_micros.is_some()
            || model.output_price_per_mtok_micros.is_some();
        Self {
            provider: model.provider.into(),
            id: model.id,
            display_name: model.display_name,
            capabilities: CapabilitiesResponse {
                chat: model.chat,
                embeddings: model.embeddings,
                transcription: model.transcription,
                ocr: model.ocr,
                image_input: model.image_input,
                pdf_input: model.pdf_input,
            },
            context_window: model.context_window,
            price: priced.then_some(PriceResponse {
                input_per_mtok_micros: model.input_price_per_mtok_micros,
                output_per_mtok_micros: model.output_price_per_mtok_micros,
                custom: false,
            }),
            key_ids: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateModelPriceRequest {
    pub provider: ProviderKindDto,
    pub model: String,
    pub input_per_mtok_micros: u64,
    pub output_per_mtok_micros: u64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ModelPriceResponse {
    pub provider: ProviderKindDto,
    pub model: String,
    pub price: PriceResponse,
    pub updated_by: String,
    pub updated_at: DateTime<Utc>,
}

impl From<ModelPrice> for ModelPriceResponse {
    fn from(price: ModelPrice) -> Self {
        Self {
            provider: price.provider.into(),
            model: price.model,
            price: PriceResponse {
                input_per_mtok_micros: Some(price.input_per_mtok_micros),
                output_per_mtok_micros: Some(price.output_per_mtok_micros),
                custom: true,
            },
            updated_by: price.updated_by,
            updated_at: price.updated_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProviderErrorResponse {
    pub provider: ProviderKindDto,
    /// The account that did not answer.
    pub key_id: Option<ProviderKeyId>,
    pub message: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ModelCatalogResponse {
    pub models: Vec<ModelResponse>,
    /// Accounts that did not answer; the others are still listed.
    pub errors: Vec<ProviderErrorResponse>,
}

impl From<ModelListing> for ModelCatalogResponse {
    fn from(listing: ModelListing) -> Self {
        let custom = listing.custom_prices;
        let served_by = listing.served_by;
        Self {
            models: listing
                .models
                .into_iter()
                .map(|model| {
                    let is_custom = custom
                        .iter()
                        .any(|(kind, id)| *kind == model.provider && *id == model.id);
                    let key_ids = served_by
                        .iter()
                        .filter(|(kind, id, _)| *kind == model.provider && *id == model.id)
                        .map(|(_, _, key)| *key)
                        .collect();
                    let mut response = ModelResponse {
                        key_ids,
                        ..ModelResponse::from(model)
                    };
                    if let Some(price) = response.price.as_mut() {
                        price.custom = is_custom;
                    }
                    response
                })
                .collect(),
            errors: listing
                .failures
                .into_iter()
                .map(|failure| ProviderErrorResponse {
                    provider: failure.provider.into(),
                    key_id: failure.key,
                    message: failure.message,
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ModelRefDto {
    pub provider: ProviderKindDto,
    pub model: String,
    /// The only account of the provider that serves the model. Without one,
    /// Matos picks among the usable accounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key_id: Option<ProviderKeyId>,
}

impl From<ModelRef> for ModelRefDto {
    fn from(model: ModelRef) -> Self {
        Self {
            provider: model.provider.into(),
            model: model.model,
            key_id: model.key,
        }
    }
}

impl From<ModelRefDto> for ModelRef {
    fn from(model: ModelRefDto) -> Self {
        Self {
            provider: model.provider.into(),
            model: model.model,
            key: model.key_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
pub struct ModelAssignmentsDto {
    pub extractor: ModelRefDto,
    pub judge: ModelRefDto,
    pub writer: ModelRefDto,
    pub embeddings: ModelRefDto,
    /// The model that transcribes audio (mistral or openai_compatible only).
    /// On a PUT, an absent key keeps the current transcriber and an explicit
    /// `null` clears it.
    #[serde(default, deserialize_with = "present_or_null")]
    #[schema(value_type = Option<ModelRefDto>)]
    pub transcriber: Option<Option<ModelRefDto>>,
    /// The model that reads PDFs (mistral only). On a PUT, an absent key keeps
    /// the current reader and an explicit `null` clears it.
    #[serde(default, deserialize_with = "present_or_null")]
    #[schema(value_type = Option<ModelRefDto>)]
    pub reader: Option<Option<ModelRefDto>>,
    /// The model of the Captain, the chat agent (a chat model that calls
    /// tools). On a PUT, an absent key keeps the current captain and an
    /// explicit `null` clears it; without one, the writer's model serves.
    #[serde(default, deserialize_with = "present_or_null")]
    #[schema(value_type = Option<ModelRefDto>)]
    pub captain: Option<Option<ModelRefDto>>,
    /// The model of the Intervenant, the agent that acts on a client's Odoo and
    /// n8n instances (a chat model that calls tools). On a PUT, an absent key
    /// keeps the current one and an explicit `null` clears it; without one,
    /// the writer's model serves.
    #[serde(default, deserialize_with = "present_or_null")]
    #[schema(value_type = Option<ModelRefDto>)]
    pub integrator: Option<Option<ModelRefDto>>,
    /// The model of the Routeur, which picks the specialized agent of a task
    /// sent with `assignee_agent_id: "auto"` (a chat model). On a PUT, an
    /// absent key keeps the current one and an explicit `null` clears it;
    /// without one, such tasks go to the Généraliste.
    #[serde(default, deserialize_with = "present_or_null")]
    #[schema(value_type = Option<ModelRefDto>)]
    pub router: Option<Option<ModelRefDto>>,
    /// The Anthropic model Claude Code runs on. When absent on a PUT, the
    /// current value (or the default) is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executor: Option<String>,
    /// Per role name (extractor, judge, writer, captain, integrator), the
    /// models to try in order when every key of the role's provider is paused
    /// or failing. On a PUT, an absent key keeps the current chains and a
    /// present one replaces them all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallbacks: Option<BTreeMap<String, Vec<ModelRefDto>>>,
}

fn present_or_null<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

impl From<ModelAssignments> for ModelAssignmentsDto {
    fn from(assignments: ModelAssignments) -> Self {
        Self {
            extractor: assignments.extractor.into(),
            judge: assignments.judge.into(),
            writer: assignments.writer.into(),
            embeddings: assignments.embeddings.into(),
            transcriber: Some(assignments.transcriber.map(Into::into)),
            reader: Some(assignments.reader.map(Into::into)),
            captain: Some(assignments.captain.map(Into::into)),
            integrator: Some(assignments.integrator.map(Into::into)),
            router: Some(assignments.router.map(Into::into)),
            executor: Some(assignments.executor.as_str().to_owned()),
            fallbacks: Some(
                assignments
                    .fallbacks
                    .into_iter()
                    .map(|(role, chain)| {
                        (
                            role.as_str().to_owned(),
                            chain.into_iter().map(Into::into).collect(),
                        )
                    })
                    .collect(),
            ),
        }
    }
}

impl ModelAssignmentsDto {
    pub fn into_assignments(
        self,
        current: Option<&ModelAssignments>,
    ) -> Result<ModelAssignments, CoreError> {
        let executor = match self.executor {
            Some(model) => ExecutorModel::try_from(model)?,
            None => current.map(|c| c.executor.clone()).unwrap_or_default(),
        };
        let transcriber = match self.transcriber {
            Some(chosen) => chosen.map(Into::into),
            None => current.and_then(|c| c.transcriber.clone()),
        };
        let reader = match self.reader {
            Some(chosen) => chosen.map(Into::into),
            None => current.and_then(|c| c.reader.clone()),
        };
        let captain = match self.captain {
            Some(chosen) => chosen.map(Into::into),
            None => current.and_then(|c| c.captain.clone()),
        };
        let integrator = match self.integrator {
            Some(chosen) => chosen.map(Into::into),
            None => current.and_then(|c| c.integrator.clone()),
        };
        let router = match self.router {
            Some(chosen) => chosen.map(Into::into),
            None => current.and_then(|c| c.router.clone()),
        };
        let fallbacks = match self.fallbacks {
            Some(chains) => chains
                .into_iter()
                .map(|(name, chain)| {
                    let role = AgentRole::ALL
                        .into_iter()
                        .find(|role| role.as_str() == name)
                        .ok_or_else(|| CoreError::Invalid(format!("unknown role {name}")))?;
                    Ok((role, chain.into_iter().map(Into::into).collect()))
                })
                .collect::<Result<_, CoreError>>()?,
            None => current.map(|c| c.fallbacks.clone()).unwrap_or_default(),
        };
        Ok(ModelAssignments {
            extractor: self.extractor.into(),
            judge: self.judge.into(),
            writer: self.writer.into(),
            embeddings: self.embeddings.into(),
            transcriber,
            reader,
            captain,
            integrator,
            router,
            executor,
            fallbacks,
        })
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ModelAssignmentsResponse {
    /// `null` while the organization has chosen nothing: runs then use the
    /// worker's default endpoint.
    pub assignments: Option<ModelAssignmentsDto>,
}

/// A coding agent an execution can run on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "kebab-case")]
pub enum HarnessDto {
    ClaudeCode,
    Codex,
    MistralVibe,
    Antigravity,
}

impl From<Harness> for HarnessDto {
    fn from(harness: Harness) -> Self {
        match harness {
            Harness::ClaudeCode => Self::ClaudeCode,
            Harness::Codex => Self::Codex,
            Harness::MistralVibe => Self::MistralVibe,
            Harness::Antigravity => Self::Antigravity,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HarnessResponse {
    pub id: HarnessDto,
    pub name: &'static str,
    /// The provider whose key the execution uses: the initiator's own key,
    /// else the organization's.
    pub provider: ProviderKindDto,
    pub default_model: &'static str,
    /// Every model the harness accepts, `default_model` first.
    pub models: Vec<&'static str>,
}

impl From<Harness> for HarnessResponse {
    fn from(harness: Harness) -> Self {
        Self {
            id: harness.into(),
            name: harness.name(),
            provider: harness.provider().into(),
            default_model: harness.default_model(),
            models: harness.models(),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct HarnessListResponse {
    pub harnesses: Vec<HarnessResponse>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use matos_core::domain::execution::harness::Harness;

    #[test]
    fn kinds_use_the_wire_names_of_the_domain() {
        for kind in ProviderKind::ALL {
            let dto = ProviderKindDto::from(kind);
            assert_eq!(
                serde_json::to_value(dto).unwrap(),
                serde_json::Value::String(kind.as_str().to_owned())
            );
            assert_eq!(ProviderKind::from(dto), kind);
        }
    }

    fn dto(executor: Option<&str>) -> ModelAssignmentsDto {
        let defaults = ModelAssignmentsDto::from(ModelAssignments::defaults("chat", "embed"));
        ModelAssignmentsDto {
            executor: executor.map(str::to_owned),
            ..defaults
        }
    }

    #[test]
    fn an_absent_executor_keeps_the_current_one_or_the_default() {
        let mut current = ModelAssignments::defaults("chat", "embed");
        current.executor = ExecutorModel::new(Harness::ClaudeCode, "claude-opus-5").unwrap();

        let kept = dto(None).into_assignments(Some(&current)).unwrap();
        let defaulted = dto(None).into_assignments(None).unwrap();
        let replaced = dto(Some("claude-haiku-5-5"))
            .into_assignments(Some(&current))
            .unwrap();

        assert_eq!(kept.executor.as_str(), "claude-opus-5");
        assert_eq!(defaulted.executor, ExecutorModel::default());
        assert_eq!(replaced.executor.as_str(), "claude-haiku-5-5");
        assert!(dto(Some(" ")).into_assignments(None).is_err());
    }

    #[test]
    fn a_codex_model_can_be_assigned_as_executor_and_a_foreign_one_is_refused() {
        let current = ModelAssignments::defaults("chat", "embed");
        let codex = dto(Some("gpt-5.5"))
            .into_assignments(Some(&current))
            .unwrap();
        assert_eq!(codex.executor.harness(), Harness::Codex);
        assert_eq!(codex.executor.as_str(), "gpt-5.5");
        let refused = dto(Some("mistral-large"))
            .into_assignments(Some(&current))
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("claude-code")
                && refused.contains("codex")
                && refused.contains("antigravity on gemini-4-argon"),
            "{refused}"
        );
    }

    #[test]
    fn the_openai_provider_kind_round_trips_on_the_wire() {
        let kind: ProviderKindDto = serde_json::from_value(serde_json::json!("openai")).unwrap();
        assert_eq!(ProviderKind::from(kind), ProviderKind::OpenAi);
        assert_eq!(ProviderKindDto::from(ProviderKind::OpenAi), kind);
        assert_eq!(serde_json::to_value(kind).unwrap(), "openai");
    }

    #[test]
    fn a_gemini_model_can_be_assigned_as_executor_with_the_antigravity_harness() {
        let current = ModelAssignments::defaults("chat", "embed");
        let gemini = dto(Some("gemini-3.8-flash"))
            .into_assignments(Some(&current))
            .unwrap();
        assert_eq!(gemini.executor.harness(), Harness::Antigravity);
        assert_eq!(gemini.executor.as_str(), "gemini-3.8-flash");
    }

    #[test]
    fn the_google_provider_kind_round_trips_on_the_wire() {
        let kind: ProviderKindDto = serde_json::from_value(serde_json::json!("google")).unwrap();
        assert_eq!(ProviderKind::from(kind), ProviderKind::Google);
        assert_eq!(ProviderKindDto::from(ProviderKind::Google), kind);
        assert_eq!(serde_json::to_value(kind).unwrap(), "google");
    }

    fn wire(transcriber: Option<serde_json::Value>) -> ModelAssignmentsDto {
        let mut body = serde_json::json!({
            "extractor": {"provider": "mistral", "model": "m"},
            "judge": {"provider": "mistral", "model": "m"},
            "writer": {"provider": "mistral", "model": "m"},
            "embeddings": {"provider": "mistral", "model": "e"},
        });
        if let Some(value) = transcriber {
            body["transcriber"] = value;
        }
        serde_json::from_value(body).unwrap()
    }

    #[test]
    fn an_absent_transcriber_keeps_the_current_one_and_null_clears_it() {
        let mut current = ModelAssignments::defaults("chat", "embed");
        current.transcriber = Some(ModelRef {
            provider: ProviderKind::Mistral,
            model: "voxtral-mini-latest".into(),
            key: None,
        });

        let kept = wire(None).into_assignments(Some(&current)).unwrap();
        let cleared = wire(Some(serde_json::Value::Null))
            .into_assignments(Some(&current))
            .unwrap();
        let replaced = wire(Some(
            serde_json::json!({"provider": "openai_compatible", "model": "whisper-1"}),
        ))
        .into_assignments(Some(&current))
        .unwrap();
        let first_time = wire(None).into_assignments(None).unwrap();

        assert_eq!(kept.transcriber, current.transcriber);
        assert_eq!(cleared.transcriber, None);
        assert_eq!(
            replaced.transcriber.map(|m| (m.provider, m.model)),
            Some((ProviderKind::OpenAiCompatible, "whisper-1".to_owned()))
        );
        assert_eq!(first_time.transcriber, None);
    }

    #[test]
    fn a_stored_transcriber_is_serialized_and_none_is_an_explicit_null() {
        let mut assignments = ModelAssignments::defaults("chat", "embed");
        let none = serde_json::to_value(ModelAssignmentsDto::from(assignments.clone())).unwrap();
        assignments.transcriber = Some(ModelRef {
            provider: ProviderKind::Mistral,
            model: "voxtral-mini-latest".into(),
            key: None,
        });
        let some = serde_json::to_value(ModelAssignmentsDto::from(assignments)).unwrap();

        assert_eq!(none["transcriber"], serde_json::Value::Null);
        assert_eq!(some["transcriber"]["model"], "voxtral-mini-latest");
    }

    fn wire_reader(reader: Option<serde_json::Value>) -> ModelAssignmentsDto {
        let mut body = serde_json::to_value(wire(None)).unwrap();
        body.as_object_mut().unwrap().remove("reader");
        if let Some(value) = reader {
            body["reader"] = value;
        }
        serde_json::from_value(body).unwrap()
    }

    #[test]
    fn an_absent_reader_keeps_the_current_one_and_null_clears_it() {
        let mut current = ModelAssignments::defaults("chat", "embed");
        current.reader = Some(ModelRef {
            provider: ProviderKind::Mistral,
            model: "mistral-ocr-latest".into(),
            key: None,
        });

        let kept = wire_reader(None).into_assignments(Some(&current)).unwrap();
        let cleared = wire_reader(Some(serde_json::Value::Null))
            .into_assignments(Some(&current))
            .unwrap();
        let replaced = wire_reader(Some(
            serde_json::json!({"provider": "mistral", "model": "mistral-ocr-2505"}),
        ))
        .into_assignments(Some(&current))
        .unwrap();
        let first_time = wire_reader(None).into_assignments(None).unwrap();

        assert_eq!(kept.reader, current.reader);
        assert_eq!(cleared.reader, None);
        assert_eq!(
            replaced.reader.map(|m| (m.provider, m.model)),
            Some((ProviderKind::Mistral, "mistral-ocr-2505".to_owned()))
        );
        assert_eq!(first_time.reader, None);
    }

    #[test]
    fn a_stored_reader_is_serialized_and_none_is_an_explicit_null() {
        let mut assignments = ModelAssignments::defaults("chat", "embed");
        let none = serde_json::to_value(ModelAssignmentsDto::from(assignments.clone())).unwrap();
        assignments.reader = Some(ModelRef {
            provider: ProviderKind::Mistral,
            model: "mistral-ocr-latest".into(),
            key: None,
        });
        let some = serde_json::to_value(ModelAssignmentsDto::from(assignments)).unwrap();

        assert_eq!(none["reader"], serde_json::Value::Null);
        assert_eq!(some["reader"]["model"], "mistral-ocr-latest");
    }

    #[test]
    fn a_model_without_any_price_has_none() {
        let model = CatalogModel {
            provider: ProviderKind::Mistral,
            id: "m".into(),
            display_name: "M".into(),
            chat: true,
            embeddings: false,
            transcription: false,
            ocr: false,
            image_input: false,
            pdf_input: false,
            context_window: None,
            input_price_per_mtok_micros: None,
            output_price_per_mtok_micros: None,
        };
        assert!(ModelResponse::from(model).price.is_none());
    }

    fn wire_captain(captain: Option<serde_json::Value>) -> ModelAssignmentsDto {
        let mut body = serde_json::to_value(dto(None)).unwrap();
        body.as_object_mut().unwrap().remove("captain");
        if let Some(value) = captain {
            body["captain"] = value;
        }
        serde_json::from_value(body).unwrap()
    }

    #[test]
    fn an_absent_captain_keeps_the_current_one_and_null_clears_it() {
        let mut current = ModelAssignments::defaults("chat", "embed");
        current.captain = Some(ModelRef {
            provider: matos_core::domain::provider::ProviderKind::Anthropic,
            model: "claude-sonnet-5-5".into(),
            key: None,
        });
        let kept = wire_captain(None).into_assignments(Some(&current)).unwrap();
        let cleared = wire_captain(Some(serde_json::Value::Null))
            .into_assignments(Some(&current))
            .unwrap();
        let replaced = wire_captain(Some(
            serde_json::json!({"provider": "mistral", "model": "mistral-large"}),
        ))
        .into_assignments(Some(&current))
        .unwrap();
        let first_time = wire_captain(None).into_assignments(None).unwrap();
        assert_eq!(kept.captain, current.captain);
        assert_eq!(cleared.captain, None);
        assert_eq!(
            replaced.captain.map(|m| (m.provider, m.model)),
            Some((
                matos_core::domain::provider::ProviderKind::Mistral,
                "mistral-large".to_owned()
            ))
        );
        assert_eq!(first_time.captain, None);
    }

    #[test]
    fn an_absent_router_keeps_the_current_one_and_null_clears_it() {
        let mut current = ModelAssignments::defaults("chat", "embed");
        current.router = Some(ModelRef {
            provider: matos_core::domain::provider::ProviderKind::Anthropic,
            model: "claude-haiku-5-5".into(),
            key: None,
        });
        let wire = |router: Option<serde_json::Value>| {
            let mut body = serde_json::to_value(dto(None)).unwrap();
            body.as_object_mut().unwrap().remove("router");
            if let Some(value) = router {
                body["router"] = value;
            }
            serde_json::from_value::<ModelAssignmentsDto>(body).unwrap()
        };
        let kept = wire(None).into_assignments(Some(&current)).unwrap();
        let cleared = wire(Some(serde_json::Value::Null))
            .into_assignments(Some(&current))
            .unwrap();
        assert_eq!(kept.router, current.router);
        assert_eq!(cleared.router, None);
        assert_eq!(
            ModelAssignmentsDto::from(current).router,
            Some(Some(ModelRefDto {
                key_id: None,
                provider: ProviderKindDto::Anthropic,
                model: "claude-haiku-5-5".into()
            }))
        );
    }
}
