use chrono::Utc;
use matos_common::{CoreError, OrganizationId};

use super::{
    AgentRole, KeyQuery, KeyRefusal, KeyScope, ModelAssignments, ModelRef, ModelTarget, NoTarget,
    ProviderAccess, ProviderKey, ProviderKind, RoutingStrategy, all_paused, candidates,
    ports::{CatalogModel, ModelAssignmentRepository, ProviderKeyRepository},
};
use crate::domain::{
    agent::SecretToken,
    authorization::{AccessRequest, Action, ResourceKind, Subject, ports::Authorizer, require},
};

#[derive(Debug, Clone)]
pub struct PutProvider {
    pub subject: Subject,
    pub kind: ProviderKind,
    pub secret: SecretToken,
    pub base_url: Option<String>,
}

pub struct ProviderService<'a, P, M, A> {
    providers: P,
    assignments: M,
    authorizer: &'a A,
}

/// The scope of the personal keys `subject` may use: their own, and none when
/// an agent acts for them.
fn own_scope(subject: &Subject) -> Option<KeyScope> {
    subject.actor.is_none().then(|| KeyScope::Member {
        subject: subject.id.clone(),
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CallKeys {
    pub accesses: Vec<ProviderAccess>,
    pub all_paused: bool,
    pub refusal: Option<KeyRefusal>,
}

/// The keys one call may use, in order: those of `member`, then the
/// organization's; the pinned one alone when there is one.
pub async fn keys_for_call<P: ProviderKeyRepository>(
    providers: &mut P,
    organization_id: OrganizationId,
    member: Option<&KeyScope>,
    KeyQuery {
        kind,
        pinned,
        key_use,
    }: KeyQuery,
) -> Result<CallKeys, CoreError> {
    let (mut own, own_strategy) = match member {
        Some(scope) => (
            providers.list(organization_id, scope, Some(kind)).await?,
            providers.strategy(organization_id, scope, kind).await?,
        ),
        None => (Vec::new(), RoutingStrategy::Priority),
    };
    let mut shared = providers
        .list(organization_id, &KeyScope::Organization, Some(kind))
        .await?;
    let shared_strategy = providers
        .strategy(organization_id, &KeyScope::Organization, kind)
        .await?;
    let asked = |key: &ProviderKey| key.enabled && pinned.is_none_or(|id| key.id == id);
    own.retain(asked);
    shared.retain(asked);
    let connected = !own.is_empty() || !shared.is_empty();
    let usable = |key: &ProviderKey| key_use.accepts(key.auth());
    own.retain(usable);
    shared.retain(usable);
    let refusal = match (own.is_empty() && shared.is_empty(), connected) {
        (true, true) => Some(KeyRefusal::TokenOnly),
        (true, false) if pinned.is_some() => Some(KeyRefusal::AccountUnusable),
        _ => None,
    };
    let now = Utc::now();
    Ok(CallKeys {
        all_paused: all_paused(&own, &shared, now),
        refusal,
        accesses: candidates(own, own_strategy, shared, shared_strategy, now),
    })
}

fn target_of(model: ModelRef, accesses: Vec<ProviderAccess>) -> Option<ModelTarget> {
    let mut accesses = accesses.into_iter();
    let access = accesses.next()?;
    Some(ModelTarget {
        model,
        access: Some(access),
        fallbacks: accesses.collect(),
        effort: None,
    })
}

impl<'a, P, M, A> ProviderService<'a, P, M, A>
where
    P: ProviderKeyRepository,
    M: ModelAssignmentRepository,
    A: Authorizer,
{
    pub fn new(providers: P, assignments: M, authorizer: &'a A) -> Self {
        Self {
            providers,
            assignments,
            authorizer,
        }
    }

    /// Every enabled key: the subject's own, then the organization's.
    pub async fn accesses(
        mut self,
        subject: Subject,
        action: Action,
    ) -> Result<Vec<ProviderAccess>, CoreError> {
        let organization_id = subject.organization_id;
        let own = own_scope(&subject);
        self.require(subject, action, ResourceKind::Provider, None)
            .await?;
        self.all_accesses(organization_id, own.as_ref()).await
    }

    pub async fn assignments(
        mut self,
        subject: Subject,
    ) -> Result<Option<ModelAssignments>, CoreError> {
        let organization_id = subject.organization_id;
        self.require(
            subject,
            Action::ProviderRead,
            ResourceKind::ModelAssignments,
            None,
        )
        .await?;
        self.assignments.get(organization_id).await
    }

    pub async fn assign(
        mut self,
        subject: Subject,
        assignments: ModelAssignments,
    ) -> Result<ModelAssignments, CoreError> {
        let organization_id = subject.organization_id;
        self.require(
            subject.clone(),
            Action::ModelsAssign,
            ResourceKind::ModelAssignments,
            None,
        )
        .await?;
        assignments.check_transcriber()?;
        assignments.check_reader()?;
        let own = own_scope(&subject);
        let kinds = |accesses: Vec<ProviderAccess>| -> Vec<ProviderKind> {
            accesses.into_iter().map(|access| access.kind).collect()
        };
        let shared = kinds(self.all_accesses(organization_id, None).await?);
        let configured = kinds(self.all_accesses(organization_id, own.as_ref()).await?);
        let before = self.assignments.get(organization_id).await?;
        for role in AgentRole::ALL {
            let Some(chosen) = assignments.for_role(role) else {
                continue;
            };
            let provider = chosen.provider;
            if role == AgentRole::Embeddings && !shared.contains(&provider) {
                return Err(CoreError::Invalid(format!(
                    "{} has no organization key, which the search index needs",
                    provider.as_str()
                )));
            }
            if !configured.contains(&provider) {
                return Err(CoreError::Invalid(format!(
                    "{} has no key you can use (role {})",
                    provider.as_str(),
                    role.as_str()
                )));
            }
            let kept: Vec<&ModelRef> = before
                .iter()
                .flat_map(|before| before.models_of(role))
                .collect();
            let member = own.as_ref().filter(|_| role != AgentRole::Embeddings);
            for model in assignments
                .models_of(role)
                .filter(|model| !kept.contains(model))
            {
                let keys = keys_for_call(
                    &mut self.providers,
                    organization_id,
                    member,
                    KeyQuery::from(model),
                )
                .await?;
                let reason = match keys.refusal {
                    None => continue,
                    Some(KeyRefusal::TokenOnly) => {
                        "is only connected with a Claude Code token: add an API key"
                    }
                    Some(KeyRefusal::AccountUnusable) => {
                        "has no such account you can use for this role"
                    }
                };
                return Err(CoreError::Invalid(format!(
                    "{} {reason} (role {})",
                    model.provider.as_str(),
                    role.as_str()
                )));
            }
        }
        self.assignments
            .put(organization_id, &assignments, &subject.id)
            .await?;
        Ok(assignments)
    }

    pub async fn transcriber_target(
        mut self,
        subject: Subject,
    ) -> Result<Option<ModelTarget>, CoreError> {
        let organization_id = subject.organization_id;
        let own = own_scope(&subject);
        self.require(
            subject,
            Action::TranscriptionCreate,
            ResourceKind::Transcription,
            None,
        )
        .await?;
        let Some(model) = self
            .assignments
            .get(organization_id)
            .await?
            .and_then(|assignments| assignments.transcriber)
        else {
            return Ok(None);
        };
        let keys = keys_for_call(
            &mut self.providers,
            organization_id,
            own.as_ref(),
            KeyQuery::from(&model),
        )
        .await?;
        Ok(target_of(model, keys.accesses))
    }

    /// The model that serves the Captain: the organization's choice, or the
    /// writer's. No target when the organization assigned no models at all, or
    /// when its provider has no key a direct call may use (other than the
    /// worker's own endpoint).
    pub async fn captain_target(
        mut self,
        subject: Subject,
    ) -> Result<Result<ModelTarget, NoTarget>, CoreError> {
        let organization_id = subject.organization_id;
        let own = own_scope(&subject);
        self.require(
            subject,
            Action::ConversationWrite,
            ResourceKind::Conversation,
            None,
        )
        .await?;
        let Some(model) = self
            .assignments
            .get(organization_id)
            .await?
            .and_then(|assignments| assignments.for_role(AgentRole::Captain).cloned())
        else {
            return Ok(Err(NoTarget::NotConfigured));
        };
        let keys = keys_for_call(
            &mut self.providers,
            organization_id,
            own.as_ref(),
            KeyQuery::from(&model),
        )
        .await?;
        Ok(
            match (model.provider, target_of(model.clone(), keys.accesses)) {
                (_, Some(target)) => Ok(target),
                (ProviderKind::OpenAiCompatible, None) => Ok(ModelTarget {
                    model,
                    access: None,
                    fallbacks: Vec::new(),
                    effort: None,
                }),
                (_, None) => Err(keys
                    .refusal
                    .map_or(NoTarget::NotConfigured, NoTarget::Refused)),
            },
        )
    }

    /// The model of the Routeur, which has no fallback. `None` when the
    /// organization assigned none or its provider has no key.
    pub async fn router_target(
        mut self,
        subject: Subject,
    ) -> Result<Option<ModelTarget>, CoreError> {
        let organization_id = subject.organization_id;
        let own = own_scope(&subject);
        self.require(subject, Action::CardCreate, ResourceKind::Card, None)
            .await?;
        let Some(model) = self
            .assignments
            .get(organization_id)
            .await?
            .and_then(|assignments| assignments.for_role(AgentRole::Router).cloned())
        else {
            return Ok(None);
        };
        let keys = keys_for_call(
            &mut self.providers,
            organization_id,
            own.as_ref(),
            KeyQuery::from(&model),
        )
        .await?;
        Ok(
            match (model.provider, target_of(model.clone(), keys.accesses)) {
                (_, Some(target)) => Some(target),
                (ProviderKind::OpenAiCompatible, None) => Some(ModelTarget {
                    model,
                    access: None,
                    fallbacks: Vec::new(),
                    effort: None,
                }),
                (_, None) => None,
            },
        )
    }

    pub async fn reader_target(
        mut self,
        subject: Subject,
    ) -> Result<Option<ModelTarget>, CoreError> {
        let organization_id = subject.organization_id;
        let own = own_scope(&subject);
        self.require(subject, Action::DocumentRead, ResourceKind::Document, None)
            .await?;
        let Some(model) = self
            .assignments
            .get(organization_id)
            .await?
            .and_then(|assignments| assignments.reader)
        else {
            return Ok(None);
        };
        let keys = keys_for_call(
            &mut self.providers,
            organization_id,
            own.as_ref(),
            KeyQuery::from(&model),
        )
        .await?;
        Ok(target_of(model, keys.accesses))
    }

    async fn all_accesses(
        &mut self,
        organization_id: OrganizationId,
        member: Option<&KeyScope>,
    ) -> Result<Vec<ProviderAccess>, CoreError> {
        let mut accesses = Vec::new();
        for scope in member.into_iter().chain([&KeyScope::Organization]) {
            for kind in ProviderKind::ALL {
                let keys = self
                    .providers
                    .list(organization_id, scope, Some(kind))
                    .await?;
                accesses.extend(
                    keys.into_iter()
                        .filter(|key| key.enabled)
                        .map(ProviderAccess::from),
                );
            }
        }
        Ok(accesses)
    }

    async fn require(
        &self,
        subject: Subject,
        action: Action,
        kind: ResourceKind,
        id: Option<uuid::Uuid>,
    ) -> Result<(), CoreError> {
        require(
            self.authorizer,
            AccessRequest::new(subject, action, kind, id),
        )
        .await
    }
}

/// Returns the base URL to keep: only the OpenAI-compatible provider has one.
pub fn validate_provider(
    kind: ProviderKind,
    secret: &SecretToken,
    base_url: Option<String>,
) -> Result<Option<String>, CoreError> {
    match kind {
        ProviderKind::OpenAiCompatible => {
            let url = base_url
                .map(|url| url.trim().trim_end_matches('/').to_owned())
                .filter(|url| !url.is_empty())
                .ok_or_else(|| {
                    CoreError::Invalid("base_url is required for openai_compatible".into())
                })?;
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err(CoreError::Invalid(
                    "base_url must start with http:// or https://".into(),
                ));
            }
            Ok(Some(url))
        }
        ProviderKind::Anthropic
        | ProviderKind::Mistral
        | ProviderKind::OpenAi
        | ProviderKind::Google => {
            if secret.expose().trim().is_empty() {
                return Err(CoreError::Invalid(format!(
                    "an API key is required for {}",
                    kind.as_str()
                )));
            }
            Ok(None)
        }
    }
}

/// Every role must name a model its provider really offers, with the
/// capability the role needs. `catalog` holds what the configured providers
/// announced.
pub fn validate_assignments(
    assignments: &ModelAssignments,
    catalog: &[CatalogModel],
) -> Result<(), CoreError> {
    assignments.check_transcriber()?;
    assignments.check_reader()?;
    assignments.check_fallbacks()?;
    for chosen in AgentRole::ALL
        .iter()
        .flat_map(|role| assignments.fallbacks_for(*role))
    {
        let offered = catalog.iter().any(|model| {
            model.provider == chosen.provider && model.id == chosen.model && model.chat
        });
        if !offered {
            return Err(CoreError::Invalid(format!(
                "{} does not offer the chat model {} (fallback)",
                chosen.provider.as_str(),
                chosen.model
            )));
        }
    }
    for role in AgentRole::ALL {
        let Some(chosen) = assignments.for_role(role) else {
            continue;
        };
        if role == AgentRole::Embeddings && chosen.provider == ProviderKind::Anthropic {
            return Err(CoreError::Invalid(
                "anthropic offers no embeddings model".into(),
            ));
        }
        let model = catalog
            .iter()
            .find(|model| model.provider == chosen.provider && model.id == chosen.model)
            .ok_or_else(|| {
                CoreError::Invalid(format!(
                    "{} does not offer {} (role {})",
                    chosen.provider.as_str(),
                    chosen.model,
                    role.as_str()
                ))
            })?;
        let capable = match role {
            AgentRole::Embeddings => model.embeddings,
            AgentRole::Transcriber => model.transcription,
            AgentRole::Reader => model.ocr,
            _ => model.chat,
        };
        if !capable {
            return Err(CoreError::Invalid(format!(
                "{} cannot serve the {} role",
                chosen.model,
                role.as_str()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use matos_common::ProviderKeyId;

    use super::*;
    use crate::domain::{
        authorization::Decision,
        provider::{KeyPriority, KeyUse, ProviderKey, memory::MemoryKeys},
    };

    fn secret(value: &str) -> SecretToken {
        SecretToken::new(value)
    }

    #[test]
    fn an_openai_compatible_endpoint_needs_an_http_base_url() {
        let none = validate_provider(ProviderKind::OpenAiCompatible, &secret(""), None);
        assert!(matches!(none, Err(CoreError::Invalid(_))));
        let blank = validate_provider(
            ProviderKind::OpenAiCompatible,
            &secret(""),
            Some("  ".into()),
        );
        assert!(matches!(blank, Err(CoreError::Invalid(_))));
        let ftp = validate_provider(
            ProviderKind::OpenAiCompatible,
            &secret(""),
            Some("ftp://host".into()),
        );
        assert!(matches!(ftp, Err(CoreError::Invalid(_))));
        let ok = validate_provider(
            ProviderKind::OpenAiCompatible,
            &secret(""),
            Some("http://localhost:11434/v1/".into()),
        )
        .unwrap();
        assert_eq!(ok.as_deref(), Some("http://localhost:11434/v1"));
    }

    #[test]
    fn a_hosted_provider_needs_a_key_and_ignores_the_base_url() {
        for kind in [ProviderKind::Anthropic, ProviderKind::Mistral] {
            assert!(validate_provider(kind, &secret(" "), None).is_err());
            let kept = validate_provider(kind, &secret("sk-key"), Some("http://x".into())).unwrap();
            assert_eq!(kept, None);
        }
    }

    fn model(provider: ProviderKind, id: &str, chat: bool, embeddings: bool) -> CatalogModel {
        CatalogModel {
            provider,
            id: id.into(),
            display_name: id.into(),
            chat,
            embeddings,
            transcription: id.contains("voxtral") || id.contains("whisper"),
            ocr: id.contains("ocr"),
            image_input: false,
            pdf_input: false,
            context_window: None,
            input_price_per_mtok_micros: None,
            output_price_per_mtok_micros: None,
        }
    }

    fn reference(provider: ProviderKind, id: &str) -> ModelRef {
        ModelRef {
            provider,
            model: id.into(),
            key: None,
        }
    }

    fn assignments() -> ModelAssignments {
        let chat = reference(ProviderKind::Anthropic, "claude-haiku-5-5");
        ModelAssignments {
            extractor: chat.clone(),
            judge: chat.clone(),
            writer: chat,
            embeddings: reference(ProviderKind::OpenAiCompatible, "bge-m3"),
            transcriber: None,
            reader: None,
            captain: None,
            integrator: None,
            router: None,
            executor: Default::default(),
            fallbacks: Default::default(),
        }
    }

    fn catalog() -> Vec<CatalogModel> {
        vec![
            model(ProviderKind::Anthropic, "claude-haiku-5-5", true, false),
            model(ProviderKind::OpenAiCompatible, "bge-m3", false, true),
        ]
    }

    #[test]
    fn a_consistent_choice_is_accepted() {
        validate_assignments(&assignments(), &catalog()).unwrap();
    }

    #[test]
    fn a_fallback_must_be_a_chat_model_its_provider_offers() {
        let mut chosen = assignments();
        chosen.fallbacks.insert(
            AgentRole::Writer,
            vec![reference(ProviderKind::OpenAiCompatible, "bge-m3")],
        );
        assert!(validate_assignments(&chosen, &catalog()).is_err());
        chosen.fallbacks.insert(
            AgentRole::Writer,
            vec![reference(ProviderKind::Anthropic, "claude-nope")],
        );
        assert!(validate_assignments(&chosen, &catalog()).is_err());
        let mut catalog = catalog();
        catalog.push(model(ProviderKind::Mistral, "mistral-small", true, false));
        chosen.fallbacks.insert(
            AgentRole::Writer,
            vec![reference(ProviderKind::Mistral, "mistral-small")],
        );
        validate_assignments(&chosen, &catalog).unwrap();
    }

    #[test]
    fn an_unknown_model_is_refused() {
        let mut chosen = assignments();
        chosen.judge.model = "claude-nope".into();
        assert!(matches!(
            validate_assignments(&chosen, &catalog()),
            Err(CoreError::Invalid(_))
        ));
    }

    #[test]
    fn embeddings_need_an_embeddings_model_and_chat_roles_a_chat_model() {
        let mut chosen = assignments();
        chosen.embeddings = reference(ProviderKind::Anthropic, "claude-haiku-5-5");
        assert!(validate_assignments(&chosen, &catalog()).is_err());

        let mut chosen = assignments();
        chosen.writer = reference(ProviderKind::OpenAiCompatible, "bge-m3");
        assert!(validate_assignments(&chosen, &catalog()).is_err());

        let mut chosen = assignments();
        chosen.embeddings = reference(ProviderKind::OpenAiCompatible, "claude-haiku-5-5");
        assert!(validate_assignments(&chosen, &catalog()).is_err());
    }

    #[test]
    fn a_transcriber_needs_a_transcription_model_of_a_non_anthropic_provider() {
        let catalog = vec![
            model(ProviderKind::Anthropic, "claude-haiku-5-5", true, false),
            model(ProviderKind::OpenAiCompatible, "bge-m3", false, true),
            model(ProviderKind::Mistral, "voxtral-mini-latest", false, false),
            model(ProviderKind::Mistral, "mistral-small", true, false),
        ];
        let mut chosen = assignments();
        chosen.transcriber = Some(reference(ProviderKind::Mistral, "voxtral-mini-latest"));
        validate_assignments(&chosen, &catalog).unwrap();

        chosen.transcriber = Some(reference(ProviderKind::Mistral, "mistral-small"));
        assert!(validate_assignments(&chosen, &catalog).is_err());

        chosen.transcriber = Some(reference(ProviderKind::Anthropic, "claude-haiku-5-5"));
        assert!(matches!(
            validate_assignments(&chosen, &catalog),
            Err(CoreError::Invalid(message)) if message.contains("no transcription")
        ));
    }

    #[test]
    fn a_reader_needs_an_ocr_model_of_mistral() {
        let catalog = vec![
            model(ProviderKind::Anthropic, "claude-haiku-5-5", true, false),
            model(ProviderKind::OpenAiCompatible, "bge-m3", false, true),
            model(ProviderKind::Mistral, "mistral-ocr-latest", false, false),
            model(ProviderKind::Mistral, "mistral-small", true, false),
            model(ProviderKind::Mistral, "voxtral-mini-latest", false, false),
        ];
        let mut chosen = assignments();
        chosen.reader = Some(reference(ProviderKind::Mistral, "mistral-ocr-latest"));
        validate_assignments(&chosen, &catalog).unwrap();

        for id in ["mistral-small", "voxtral-mini-latest"] {
            chosen.reader = Some(reference(ProviderKind::Mistral, id));
            assert!(validate_assignments(&chosen, &catalog).is_err(), "{id}");
        }

        chosen.reader = Some(reference(ProviderKind::Anthropic, "claude-haiku-5-5"));
        assert!(matches!(
            validate_assignments(&chosen, &catalog),
            Err(CoreError::Invalid(message)) if message.contains("only mistral")
        ));

        let mut chosen = assignments();
        chosen.writer = reference(ProviderKind::Mistral, "mistral-ocr-latest");
        assert!(validate_assignments(&chosen, &catalog).is_err());
    }

    struct Allow;

    impl Authorizer for Allow {
        async fn evaluate(&self, _: &AccessRequest) -> Result<Decision, CoreError> {
            Ok(Decision::Allow)
        }
    }

    #[derive(Clone, Default)]
    struct Memory {
        keys: MemoryKeys,
        assigned: Arc<Mutex<Option<ModelAssignments>>>,
    }

    impl Memory {
        fn service(&self) -> ProviderService<'static, MemoryKeys, Self, Allow> {
            ProviderService::new(self.keys.clone(), self.clone(), &Allow)
        }

        fn add_key(&self, kind: ProviderKind, secret: &str, priority: i64) -> ProviderKeyId {
            let key = ProviderKey {
                id: ProviderKeyId::new(),
                organization_id: OrganizationId::new(),
                scope: KeyScope::Organization,
                kind,
                label: String::new(),
                secret: SecretToken::new(secret),
                base_url: None,
                preview: String::new(),
                priority: KeyPriority::try_from(priority).unwrap(),
                enabled: true,
                cooldown_until: None,
                last_used_at: None,
                created_by: "admin-1".into(),
                updated_at: chrono::Utc::now(),
            };
            let id = key.id;
            self.keys.keys.lock().unwrap().push(key);
            id
        }
    }

    impl ModelAssignmentRepository for Memory {
        async fn get(&mut self, _: OrganizationId) -> Result<Option<ModelAssignments>, CoreError> {
            Ok(self.assigned.lock().map_err(poisoned)?.clone())
        }

        async fn put(
            &mut self,
            _: OrganizationId,
            assignments: &ModelAssignments,
            _: &str,
        ) -> Result<(), CoreError> {
            *self.assigned.lock().map_err(poisoned)? = Some(assignments.clone());
            Ok(())
        }
    }

    fn poisoned<T>(_: std::sync::PoisonError<T>) -> CoreError {
        CoreError::Internal("poisoned".into())
    }

    fn subject() -> Subject {
        Subject {
            id: "admin-1".into(),
            organization_id: OrganizationId::new(),
            actor: None,
            is_admin: true,
        }
    }

    #[tokio::test]
    async fn assigning_a_provider_that_is_not_configured_is_refused() {
        let memory = Memory::default();
        let result = memory.service().assign(subject(), assignments()).await;
        assert!(matches!(result, Err(CoreError::Invalid(_))));
    }

    #[tokio::test]
    async fn an_anthropic_transcriber_is_refused_even_when_anthropic_is_configured() {
        let memory = Memory::default();
        memory.add_key(ProviderKind::Anthropic, "sk-ant", 0);
        memory.add_key(ProviderKind::OpenAiCompatible, "", 0);
        let mut chosen = assignments();
        chosen.transcriber = Some(reference(ProviderKind::Anthropic, "claude-haiku-5-5"));
        let result = memory.service().assign(subject(), chosen).await;
        assert!(matches!(result, Err(CoreError::Invalid(_))));
    }

    fn own_key(memory: &Memory, kind: ProviderKind, owner: &str) -> ProviderKeyId {
        let id = memory.add_key(kind, "own", 0);
        let mut keys = memory.keys.keys.lock().unwrap();
        keys.iter_mut().find(|key| key.id == id).unwrap().scope = KeyScope::Member {
            subject: owner.into(),
        };
        id
    }

    #[tokio::test]
    async fn an_admin_assigns_models_of_their_own_provider_but_not_of_someone_elses() {
        let memory = Memory::default();
        memory.add_key(ProviderKind::OpenAiCompatible, "", 0);
        own_key(&memory, ProviderKind::Anthropic, "someone-else");
        let refused = memory.service().assign(subject(), assignments()).await;
        assert!(matches!(refused, Err(CoreError::Invalid(_))));

        own_key(&memory, ProviderKind::Anthropic, "admin-1");
        memory
            .service()
            .assign(subject(), assignments())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn the_search_index_needs_an_organization_key() {
        let memory = Memory::default();
        memory.add_key(ProviderKind::Anthropic, "sk-ant", 0);
        own_key(&memory, ProviderKind::OpenAiCompatible, "admin-1");
        let refused = memory.service().assign(subject(), assignments()).await;
        assert!(matches!(
            refused,
            Err(CoreError::Invalid(message)) if message.contains("search index")
        ));
    }

    #[tokio::test]
    async fn a_personal_key_serves_its_owner_only_and_never_an_agent() {
        let memory = Memory::default();
        let own = own_key(&memory, ProviderKind::Anthropic, "admin-1");
        let mut chosen = assignments();
        chosen.writer = reference(ProviderKind::Anthropic, "claude-haiku-5-5");
        chosen.router = Some(reference(ProviderKind::Anthropic, "claude-haiku-5-5"));
        *memory.assigned.lock().unwrap() = Some(chosen);

        let key = |target: Option<ModelTarget>| target?.access?.key;
        let captain = memory.service().captain_target(subject()).await.unwrap();
        assert_eq!(key(captain.ok()), Some(own));
        let router = memory.service().router_target(subject()).await.unwrap();
        assert_eq!(key(router), Some(own));

        let other = Subject {
            id: "someone-else".into(),
            ..subject()
        };
        let agent = Subject {
            actor: Some("matos-agent-writer".into()),
            ..subject()
        };
        for refused in [other, agent] {
            let target = memory.service().captain_target(refused).await.unwrap();
            assert_eq!(target, Err(NoTarget::NotConfigured));
        }

        let shared = memory.add_key(ProviderKind::Anthropic, "shared", 0);
        let target = memory
            .service()
            .captain_target(subject())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(target.access.and_then(|access| access.key), Some(own));
        assert_eq!(target.fallbacks[0].key, Some(shared));
    }

    #[tokio::test]
    async fn a_disabled_key_does_not_configure_its_provider() {
        let memory = Memory::default();
        memory.add_key(ProviderKind::Anthropic, "sk-ant", 0);
        memory.add_key(ProviderKind::OpenAiCompatible, "", 0);
        memory
            .keys
            .keys
            .lock()
            .unwrap()
            .iter_mut()
            .for_each(|key| key.enabled = false);
        let result = memory.service().assign(subject(), assignments()).await;
        assert!(matches!(result, Err(CoreError::Invalid(_))));
    }

    #[tokio::test]
    async fn the_transcriber_target_needs_an_assignment_and_a_key() {
        let memory = Memory::default();
        let subject = subject();
        let none = memory
            .service()
            .transcriber_target(subject.clone())
            .await
            .unwrap();
        assert_eq!(none, None);

        memory.add_key(ProviderKind::Mistral, "sk-mistral", 0);
        let mut chosen = assignments();
        chosen.transcriber = Some(reference(ProviderKind::Mistral, "voxtral-mini-latest"));
        *memory.assigned.lock().unwrap() = Some(chosen.clone());
        let target = memory
            .service()
            .transcriber_target(subject.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(target.model.model, "voxtral-mini-latest");
        assert_eq!(
            target.access.map(|access| access.kind),
            Some(ProviderKind::Mistral)
        );

        memory.keys.keys.lock().unwrap().clear();
        let keyless = memory.service().transcriber_target(subject).await.unwrap();
        assert_eq!(keyless, None);
    }

    #[tokio::test]
    async fn the_reader_target_needs_an_assignment_and_a_key() {
        let memory = Memory::default();
        let subject = subject();
        let none = memory
            .service()
            .reader_target(subject.clone())
            .await
            .unwrap();
        assert_eq!(none, None);

        memory.add_key(ProviderKind::Mistral, "sk-mistral", 0);
        let mut chosen = assignments();
        chosen.reader = Some(reference(ProviderKind::Mistral, "mistral-ocr-latest"));
        *memory.assigned.lock().unwrap() = Some(chosen);
        let target = memory
            .service()
            .reader_target(subject.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(target.model.model, "mistral-ocr-latest");

        memory.keys.keys.lock().unwrap().clear();
        let keyless = memory.service().reader_target(subject).await.unwrap();
        assert_eq!(keyless, None);
    }

    #[tokio::test]
    async fn the_captain_target_follows_the_captain_then_the_writer() {
        let memory = Memory::default();
        let subject = subject();
        let none = memory
            .service()
            .captain_target(subject.clone())
            .await
            .unwrap();
        assert_eq!(none, Err(NoTarget::NotConfigured));

        memory.add_key(ProviderKind::Anthropic, "sk-ant-api03-x", 0);
        let mut chosen = assignments();
        chosen.writer = reference(ProviderKind::Anthropic, "claude-haiku-5-5");
        *memory.assigned.lock().unwrap() = Some(chosen.clone());
        let fallback = memory
            .service()
            .captain_target(subject.clone())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(fallback.model.model, "claude-haiku-5-5");
        assert!(fallback.access.is_some());

        chosen.captain = Some(reference(ProviderKind::Anthropic, "claude-sonnet-5-5"));
        *memory.assigned.lock().unwrap() = Some(chosen);
        let own = memory
            .service()
            .captain_target(subject)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(own.model.model, "claude-sonnet-5-5");
    }

    #[tokio::test]
    async fn a_target_lists_the_first_key_as_access_and_the_others_as_fallbacks() {
        let memory = Memory::default();
        let second = memory.add_key(ProviderKind::Anthropic, "second", 5);
        let first = memory.add_key(ProviderKind::Anthropic, "first", 1);
        let mut chosen = assignments();
        chosen.writer = reference(ProviderKind::Anthropic, "claude-haiku-5-5");
        *memory.assigned.lock().unwrap() = Some(chosen);
        let target = memory
            .service()
            .captain_target(subject())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(target.access.and_then(|access| access.key), Some(first));
        assert_eq!(
            target
                .fallbacks
                .iter()
                .map(|access| access.key)
                .collect::<Vec<_>>(),
            vec![Some(second)]
        );
    }

    #[tokio::test]
    async fn the_captain_on_the_default_endpoint_needs_no_key() {
        let memory = Memory::default();
        let mut chosen = assignments();
        chosen.writer = reference(ProviderKind::OpenAiCompatible, "bge-m3");
        *memory.assigned.lock().unwrap() = Some(chosen);
        let target = memory
            .service()
            .captain_target(subject())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(target.access, None);
        assert!(target.fallbacks.is_empty());
    }
    const TOKEN: &str = "sk-ant-oat01-abc";

    fn assigned_to_claude(memory: &Memory) {
        let mut chosen = assignments();
        chosen.writer = reference(ProviderKind::Anthropic, "claude-haiku-5-5");
        chosen.router = Some(reference(ProviderKind::Anthropic, "claude-haiku-5-5"));
        *memory.assigned.lock().unwrap() = Some(chosen);
    }

    #[tokio::test]
    async fn a_claude_code_token_never_serves_a_direct_call() {
        let memory = Memory::default();
        memory.add_key(ProviderKind::Anthropic, TOKEN, 0);
        assigned_to_claude(&memory);

        let captain = memory.service().captain_target(subject()).await.unwrap();
        assert_eq!(captain, Err(NoTarget::Refused(KeyRefusal::TokenOnly)));
        let router = memory.service().router_target(subject()).await.unwrap();
        assert_eq!(router, None);

        let api = memory.add_key(ProviderKind::Anthropic, "sk-ant-api03-x", 9);
        let target = memory
            .service()
            .captain_target(subject())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(target.access.and_then(|access| access.key), Some(api));
        assert!(target.fallbacks.is_empty());
    }

    #[tokio::test]
    async fn a_harness_takes_the_token_and_the_api_key() {
        let mut memory = Memory::default();
        let token = memory.add_key(ProviderKind::Anthropic, TOKEN, 0);
        let api = memory.add_key(ProviderKind::Anthropic, "sk-ant-api03-x", 9);
        let keys = keys_for_call(
            &mut memory.keys,
            OrganizationId::new(),
            None,
            KeyQuery::any(ProviderKind::Anthropic, KeyUse::Harness),
        )
        .await
        .unwrap();
        assert_eq!(
            keys.accesses
                .iter()
                .map(|access| access.key)
                .collect::<Vec<_>>(),
            [Some(token), Some(api)]
        );
        assert_eq!(keys.refusal, None);
    }

    #[tokio::test]
    async fn a_disabled_token_is_no_token_at_all() {
        let memory = Memory::default();
        memory.add_key(ProviderKind::Anthropic, TOKEN, 0);
        memory.keys.keys.lock().unwrap()[0].enabled = false;
        assigned_to_claude(&memory);
        let captain = memory.service().captain_target(subject()).await.unwrap();
        assert_eq!(captain, Err(NoTarget::NotConfigured));
    }

    #[tokio::test]
    async fn a_new_choice_served_by_a_token_only_is_refused_and_a_kept_one_is_not() {
        let memory = Memory::default();
        memory.add_key(ProviderKind::Anthropic, TOKEN, 0);
        memory.add_key(ProviderKind::OpenAiCompatible, "", 0);
        let claude = reference(ProviderKind::Anthropic, "claude-haiku-5-5");
        let local = assignments().embeddings;
        let mut kept = assignments();
        kept.extractor = claude.clone();
        kept.judge = local.clone();
        kept.writer = local.clone();
        *memory.assigned.lock().unwrap() = Some(kept.clone());
        memory
            .service()
            .assign(subject(), kept.clone())
            .await
            .unwrap();

        let mut captain = kept.clone();
        captain.captain = Some(claude.clone());
        let mut fallback = kept;
        fallback.fallbacks.insert(AgentRole::Writer, vec![claude]);
        for changed in [captain, fallback] {
            let refused = memory.service().assign(subject(), changed).await;
            assert!(
                matches!(&refused, Err(CoreError::Invalid(message)) if message.contains("Claude Code token")),
                "{refused:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_pinned_account_is_the_only_one_a_role_uses() {
        let memory = Memory::default();
        let first = memory.add_key(ProviderKind::Anthropic, "first", 1);
        let second = memory.add_key(ProviderKind::Anthropic, "second", 5);
        let pin = |key| {
            let mut chosen = assignments();
            chosen.captain = Some(ModelRef {
                key: Some(key),
                ..reference(ProviderKind::Anthropic, "claude-haiku-5-5")
            });
            *memory.assigned.lock().unwrap() = Some(chosen);
        };
        for key in [second, first] {
            pin(key);
            let target = memory
                .service()
                .captain_target(subject())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(target.access.and_then(|access| access.key), Some(key));
            assert!(target.fallbacks.is_empty());
        }

        let unusable = Err(NoTarget::Refused(KeyRefusal::AccountUnusable));
        memory.keys.keys.lock().unwrap()[0].enabled = false;
        let disabled = memory.service().captain_target(subject()).await.unwrap();
        assert_eq!(disabled, unusable);
        pin(own_key(&memory, ProviderKind::Anthropic, "someone-else"));
        let foreign = memory.service().captain_target(subject()).await.unwrap();
        assert_eq!(foreign, unusable);
    }

    #[tokio::test]
    async fn only_an_account_the_role_can_use_is_assigned() {
        let memory = Memory::default();
        let shared = memory.add_key(ProviderKind::Anthropic, "sk-ant", 0);
        let local = memory.add_key(ProviderKind::OpenAiCompatible, "", 0);
        let mine = own_key(&memory, ProviderKind::OpenAiCompatible, "admin-1");
        let foreign = own_key(&memory, ProviderKind::Anthropic, "someone-else");
        let assign = async |writer: ProviderKeyId, embeddings: ProviderKeyId| {
            let mut chosen = assignments();
            chosen.writer = ModelRef {
                key: Some(writer),
                ..reference(ProviderKind::Anthropic, "claude-haiku-5-5")
            };
            chosen.embeddings.key = Some(embeddings);
            memory.service().assign(subject(), chosen).await
        };
        for (writer, embeddings) in [(foreign, local), (local, local), (shared, mine)] {
            let refused = assign(writer, embeddings).await;
            assert!(
                matches!(&refused, Err(CoreError::Invalid(message)) if message.contains("no such account")),
                "{refused:?}"
            );
        }
        assign(shared, local).await.unwrap();
    }
}
