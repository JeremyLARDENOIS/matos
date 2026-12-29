use crate::domain::{
    crew::MODEL_MAX_CHARS,
    execution::harness::Harness,
    provider::{ModelRef, ProviderKind, is_model_id},
};

use super::AgentRunRefusal;

/// The model chosen for a single run, in place of the agent's: served by a
/// harness whose provider is connected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunModel {
    harness: Harness,
    model: String,
}

/// A requested model and the providers connected for the caller, member or
/// organization keys alike.
#[derive(Debug, Clone, Copy)]
pub struct ModelRequest<'a> {
    pub model: &'a str,
    pub connected: &'a [ProviderKind],
}

impl RunModel {
    pub fn harness(&self) -> Harness {
        self.harness
    }

    pub fn as_str(&self) -> &str {
        &self.model
    }

    pub fn model_ref(&self) -> ModelRef {
        ModelRef {
            provider: self.harness.provider(),
            model: self.model.clone(),
            key: None,
        }
    }
}

impl TryFrom<ModelRequest<'_>> for RunModel {
    type Error = AgentRunRefusal;

    fn try_from(request: ModelRequest<'_>) -> Result<Self, Self::Error> {
        let model = request.model.trim();
        let refused = || AgentRunRefusal::ModelNotAvailable(model.to_owned());
        if model.len() > MODEL_MAX_CHARS || !is_model_id(model) {
            return Err(refused());
        }
        let harness = Harness::of_model(model).ok_or_else(refused)?;
        if !request.connected.contains(&harness.provider()) {
            return Err(refused());
        }
        Ok(Self {
            harness,
            model: model.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(model: &str, connected: &[ProviderKind]) -> Result<RunModel, AgentRunRefusal> {
        RunModel::try_from(ModelRequest { model, connected })
    }

    #[test]
    fn a_codex_model_runs_on_codex_when_openai_is_connected() {
        let model = chosen(" gpt-6.1-sol ", &[ProviderKind::OpenAi]).unwrap();
        assert_eq!(model.harness(), Harness::Codex);
        assert_eq!(model.as_str(), "gpt-6.1-sol");
        assert_eq!(
            model.model_ref(),
            ModelRef {
                provider: ProviderKind::OpenAi,
                model: "gpt-6.1-sol".into(),
                key: None,
            }
        );
    }

    #[test]
    fn every_offered_model_is_accepted_once_its_provider_is_connected() {
        for harness in Harness::ALL {
            for model in harness.models() {
                let accepted = chosen(model, &[harness.provider()]).unwrap();
                assert_eq!(accepted.harness(), harness, "{model}");
            }
        }
    }

    #[test]
    fn a_model_whose_provider_is_not_connected_is_not_available() {
        assert_eq!(
            chosen("gpt-6.1-sol", &[ProviderKind::Anthropic]),
            Err(AgentRunRefusal::ModelNotAvailable("gpt-6.1-sol".into()))
        );
        assert!(chosen("claude-opus-5-5", &[]).is_err());
    }

    #[test]
    fn a_model_no_harness_serves_is_not_available() {
        let every = ProviderKind::ALL;
        for refused in [
            "",
            "  ",
            "gpt-4o",
            "mistral-large",
            "gemini-3.1-pro-preview",
            "claude opus",
            "anthropic:claude-opus-5-5",
            &format!("claude-{}", "a".repeat(MODEL_MAX_CHARS)),
        ] {
            let refusal = chosen(refused, &every).unwrap_err();
            assert_eq!(refusal.code(), "model_not_available", "{refused:?}");
        }
    }
}
