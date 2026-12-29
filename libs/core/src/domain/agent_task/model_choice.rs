use chrono::{DateTime, Utc};
use matos_common::ProviderKeyId;

use crate::domain::{
    crew::ModelChoice,
    execution::harness::Harness,
    provider::{KeyUse, ModelRef, ModelTarget, ProviderAccess, ProviderKey, effort::Effort},
};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChoiceRefusal {
    #[error(
        "Le fournisseur choisi pour l'agent n'existe plus : choisis-en un autre dans son onglet Runtime."
    )]
    Gone,
    #[error(
        "Le fournisseur de l'agent est personnel : seule la personne qui l'a ajouté peut lancer l'agent avec."
    )]
    Private,
    #[error("Le fournisseur « {0} » de l'agent est désactivé.")]
    Disabled(String),
    #[error("Le fournisseur « {provider} » de l'agent ne sert pas le modèle {model}.")]
    ModelNotServed { provider: String, model: String },
    #[error(
        "« {0} » est un jeton Claude Code : il sert seulement les tâches liées à un dépôt. Lie un dépôt à la tâche, ajoute une clé API Anthropic, ou choisis un autre fournisseur."
    )]
    RepositoryOnly(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServedChoice {
    pub harness: Harness,
    pub model: String,
    pub provider: String,
    pub key: ProviderKeyId,
    pub access: ProviderAccess,
    pub paused: bool,
    pub effort: Option<Effort>,
}

impl ServedChoice {
    pub fn new(
        choice: &ModelChoice,
        key: Option<ProviderKey>,
        initiated_by: &str,
        key_use: KeyUse,
        now: DateTime<Utc>,
    ) -> Result<Self, ChoiceRefusal> {
        let key = key.ok_or(ChoiceRefusal::Gone)?;
        if !key.opens_for(Some(initiated_by)) {
            return Err(ChoiceRefusal::Private);
        }
        let provider = key.name();
        if !key.enabled {
            return Err(ChoiceRefusal::Disabled(provider));
        }
        if !key_use.accepts(key.auth()) {
            return Err(ChoiceRefusal::RepositoryOnly(provider));
        }
        let Some(harness) =
            Harness::of_model(&choice.model).filter(|harness| harness.provider() == key.kind)
        else {
            return Err(ChoiceRefusal::ModelNotServed {
                provider,
                model: choice.model.clone(),
            });
        };
        let model = ModelRef {
            provider: key.kind,
            model: choice.model.clone(),
            key: None,
        };
        Ok(Self {
            harness,
            model: choice.model.clone(),
            provider,
            key: key.id,
            paused: key.paused_at(now),
            effort: choice.effort.filter(|effort| effort.accepted_by(&model)),
            access: ProviderAccess::from(key),
        })
    }

    pub fn model_ref(&self) -> ModelRef {
        ModelRef {
            provider: self.harness.provider(),
            model: self.model.clone(),
            key: None,
        }
    }

    pub fn target(&self) -> ModelTarget {
        ModelTarget {
            model: ModelRef {
                provider: self.harness.provider(),
                model: self.harness.wire_model(&self.model).to_owned(),
                key: None,
            },
            access: Some(self.access.clone()),
            fallbacks: Vec::new(),
            effort: self.effort,
        }
    }
}

pub type Served = Result<Vec<ServedChoice>, ChoiceRefusal>;

pub fn in_order(choices: Vec<Result<ServedChoice, ChoiceRefusal>>) -> Served {
    let mut refusal = None;
    let mut served = Vec::new();
    for choice in choices {
        match choice {
            Ok(choice) => served.push(choice),
            Err(error) => {
                refusal.get_or_insert(error);
            }
        }
    }
    served.sort_by_key(|choice| choice.paused);
    match refusal {
        Some(refusal) if served.is_empty() => Err(refusal),
        _ => Ok(served),
    }
}

/// The choices a run may use. `requested` is the model the run keeps, from its
/// first attempt or because a person asked for it at launch: one the agent does
/// not declare runs on the agent's provider when it serves it, and leaves the
/// list empty otherwise.
pub fn for_run(declared: &[ModelChoice], served: Served, requested: Option<&str>) -> Served {
    let Some(requested) = requested else {
        return served;
    };
    if declared.iter().any(|choice| choice.model == requested) {
        let mut served = served?;
        served.sort_by_key(|choice| choice.model != requested);
        return Ok(served);
    }
    let harness = Harness::of_model(requested);
    Ok(served
        .unwrap_or_default()
        .into_iter()
        .filter(|choice| Some(choice.harness) == harness)
        .take(1)
        .map(|choice| ServedChoice {
            model: requested.to_owned(),
            effort: None,
            ..choice
        })
        .collect())
}

pub fn keys_of(served: &[ServedChoice]) -> Vec<ProviderKeyId> {
    let Some(first) = served.first() else {
        return Vec::new();
    };
    served
        .iter()
        .filter(|choice| choice.model == first.model)
        .map(|choice| choice.key)
        .collect()
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use matos_common::OrganizationId;

    use super::*;
    use crate::domain::{
        agent::SecretToken,
        provider::{KeyPriority, KeyScope, ProviderKind},
    };

    const SONNET: &str = "claude-sonnet-5-5";
    const GEMINI: &str = "gemini-3.1-pro";

    fn key(kind: ProviderKind, scope: KeyScope) -> ProviderKey {
        ProviderKey {
            id: ProviderKeyId::new(),
            organization_id: OrganizationId::new(),
            scope,
            kind,
            label: "Équipe".into(),
            secret: SecretToken::new("secret"),
            base_url: None,
            preview: "cret".into(),
            priority: KeyPriority::default(),
            enabled: true,
            cooldown_until: None,
            last_used_at: None,
            created_by: "alice".into(),
            updated_at: Utc::now(),
        }
    }

    fn shared(kind: ProviderKind) -> ProviderKey {
        key(kind, KeyScope::Organization)
    }

    fn choice(key: &ProviderKey, model: &str) -> ModelChoice {
        ModelChoice {
            key: key.id,
            model: model.into(),
            effort: Some(Effort::Medium),
        }
    }

    fn serve(key: &ProviderKey, model: &str) -> Result<ServedChoice, ChoiceRefusal> {
        serve_for(key, model, KeyUse::Harness)
    }

    fn serve_for(
        key: &ProviderKey,
        model: &str,
        key_use: KeyUse,
    ) -> Result<ServedChoice, ChoiceRefusal> {
        ServedChoice::new(
            &choice(key, model),
            Some(key.clone()),
            "alice",
            key_use,
            Utc::now(),
        )
    }

    #[test]
    fn a_claude_code_token_serves_a_repository_task_only() {
        let mut token = shared(ProviderKind::Anthropic);
        token.secret = SecretToken::new("sk-ant-oat01-abc");
        assert!(serve_for(&token, SONNET, KeyUse::Harness).is_ok());
        assert_eq!(
            serve_for(&token, SONNET, KeyUse::Direct),
            Err(ChoiceRefusal::RepositoryOnly("Équipe".into()))
        );
        assert!(serve_for(&shared(ProviderKind::Anthropic), SONNET, KeyUse::Direct).is_ok());
    }

    #[test]
    fn a_choice_goes_out_with_its_own_key_and_the_wire_model() {
        let google = shared(ProviderKind::Google);
        let served = serve(&google, GEMINI).unwrap();
        let target = served.target();
        assert_eq!(served.model_ref().model, GEMINI);
        assert_eq!(target.model.model, "gemini-3.1-pro-preview");
        assert_eq!(target.access.and_then(|access| access.key), Some(google.id));
        assert!(target.fallbacks.is_empty());
        assert_eq!(target.effort, None);
        let sonnet = serve(&shared(ProviderKind::Anthropic), SONNET).unwrap();
        assert_eq!(sonnet.target().effort, Some(Effort::Medium));
    }

    #[test]
    fn a_personal_provider_opens_for_its_owner_only() {
        let member = |subject: &str| {
            key(
                ProviderKind::Anthropic,
                KeyScope::Member {
                    subject: subject.into(),
                },
            )
        };
        assert!(serve(&member("alice"), SONNET).is_ok());
        assert_eq!(serve(&member("bob"), SONNET), Err(ChoiceRefusal::Private));
        assert!(!member("bob").opens_for(None));
    }

    #[test]
    fn a_missing_disabled_or_foreign_provider_says_why() {
        let mut anthropic = shared(ProviderKind::Anthropic);
        assert_eq!(
            ServedChoice::new(
                &choice(&anthropic, SONNET),
                None,
                "alice",
                KeyUse::Direct,
                Utc::now()
            ),
            Err(ChoiceRefusal::Gone)
        );
        assert_eq!(
            serve(&anthropic, GEMINI),
            Err(ChoiceRefusal::ModelNotServed {
                provider: "Équipe".into(),
                model: GEMINI.into()
            })
        );
        anthropic.enabled = false;
        assert_eq!(
            serve(&anthropic, SONNET),
            Err(ChoiceRefusal::Disabled("Équipe".into()))
        );
    }

    #[test]
    fn the_fallback_serves_when_the_first_choice_cannot() {
        let mut anthropic = shared(ProviderKind::Anthropic);
        let google = shared(ProviderKind::Google);
        let models = |served: Served| {
            served
                .unwrap()
                .into_iter()
                .map(|choice| choice.model)
                .collect::<Vec<_>>()
        };
        let both = |anthropic: &ProviderKey| {
            in_order(vec![serve(anthropic, SONNET), serve(&google, GEMINI)])
        };
        assert_eq!(models(both(&anthropic)), [SONNET, GEMINI]);
        anthropic.cooldown_until = Some(Utc::now() + Duration::minutes(5));
        assert_eq!(models(both(&anthropic)), [GEMINI, SONNET]);
        anthropic.enabled = false;
        assert_eq!(models(both(&anthropic)), [GEMINI]);
        assert_eq!(
            in_order(vec![serve(&anthropic, SONNET)]),
            Err(ChoiceRefusal::Disabled("Équipe".into()))
        );
        assert_eq!(in_order(Vec::new()), Ok(Vec::new()));
    }

    #[test]
    fn a_run_keeps_the_model_it_was_given() {
        let anthropic = shared(ProviderKind::Anthropic);
        let google = shared(ProviderKind::Google);
        let declared = [choice(&anthropic, SONNET), choice(&google, GEMINI)];
        let served = || in_order(vec![serve(&anthropic, SONNET), serve(&google, GEMINI)]);
        let run = |requested| {
            for_run(&declared, served(), requested)
                .unwrap()
                .into_iter()
                .map(|choice| (choice.key, choice.model))
                .collect::<Vec<_>>()
        };
        assert_eq!(run(None).len(), 2);
        assert_eq!(run(Some(GEMINI))[0], (google.id, GEMINI.into()));
        assert_eq!(
            run(Some("claude-opus-5-5")),
            [(anthropic.id, "claude-opus-5-5".into())]
        );
        let undeclared = for_run(&declared, served(), Some("claude-opus-5-5")).unwrap();
        assert_eq!(undeclared[0].effort, None);
        assert_eq!(run(Some("gpt-6-luna")), []);
        assert_eq!(
            for_run(&declared, Err(ChoiceRefusal::Gone), Some(SONNET)),
            Err(ChoiceRefusal::Gone)
        );
        assert_eq!(
            for_run(&declared, Err(ChoiceRefusal::Gone), Some("gpt-6-luna")),
            Ok(Vec::new())
        );
    }

    #[test]
    fn only_a_fallback_with_the_same_model_can_take_over_a_running_task() {
        let (first, second) = (
            shared(ProviderKind::Anthropic),
            shared(ProviderKind::Anthropic),
        );
        let google = shared(ProviderKind::Google);
        let keys = |choices| keys_of(&in_order(choices).unwrap());
        assert_eq!(
            keys(vec![serve(&first, SONNET), serve(&second, SONNET)]),
            [first.id, second.id]
        );
        assert_eq!(
            keys(vec![serve(&first, SONNET), serve(&google, GEMINI)]),
            [first.id]
        );
        assert_eq!(keys(Vec::new()), []);
    }
}
