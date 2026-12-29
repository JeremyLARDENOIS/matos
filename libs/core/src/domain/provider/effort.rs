use std::fmt;

use super::{ModelRef, ProviderKind};
use crate::domain::execution::harness::{ANTIGRAVITY_MODELS, CODEX_MODELS, MISTRAL_VIBE_MODELS};

const CLAUDE_WITHOUT_EFFORT: [&str; 10] = [
    "claude-2",
    "claude-3",
    "claude-instant",
    "claude-haiku-4",
    "claude-sonnet-4-0",
    "claude-sonnet-4-2025",
    "claude-sonnet-4-5",
    "claude-opus-4-0",
    "claude-opus-4-1",
    "claude-opus-4-2025",
];
const GEMINI_WITHOUT_MEDIUM: &str = "gemini-3.1-pro";
const MISTRAL_HIGH_ONLY: &str = "mistral-medium-3.5";

/// How hard a model thinks before it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effort {
    Low,
    Medium,
    High,
}

impl Effort {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }

    pub fn from_setting(setting: &str) -> Option<Self> {
        match setting {
            "Faible" => Some(Self::Low),
            "Moyen" => Some(Self::Medium),
            "Élevé" => Some(Self::High),
            _ => None,
        }
    }

    pub fn accepted_by(self, model: &ModelRef) -> bool {
        match model.provider {
            ProviderKind::Anthropic => {
                model.model.starts_with("claude-")
                    && !CLAUDE_WITHOUT_EFFORT
                        .iter()
                        .any(|prefix| model.model.starts_with(prefix))
            }
            ProviderKind::OpenAi => CODEX_MODELS.contains(&model.model.as_str()),
            ProviderKind::Google => match known(&ANTIGRAVITY_MODELS, &model.model) {
                Some(GEMINI_WITHOUT_MEDIUM) => self != Self::Medium,
                known => known.is_some(),
            },
            ProviderKind::Mistral => match known(&MISTRAL_VIBE_MODELS, &model.model) {
                Some(MISTRAL_HIGH_ONLY) => self == Self::High,
                known => known.is_some(),
            },
            ProviderKind::OpenAiCompatible => false,
        }
    }
}

fn known(table: &[(&'static str, &str)], model: &str) -> Option<&'static str> {
    table
        .iter()
        .find(|(id, wire)| *id == model || *wire == model)
        .map(|(id, _)| *id)
}

impl fmt::Display for Effort {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Effort::{High, Low, Medium};

    fn accepted(provider: ProviderKind, model: &str) -> Vec<Effort> {
        let model = ModelRef {
            provider,
            model: model.into(),
            key: None,
        };
        [Low, Medium, High]
            .into_iter()
            .filter(|effort| effort.accepted_by(&model))
            .collect()
    }

    #[test]
    fn a_setting_of_the_console_reads_as_an_effort_and_auto_as_none() {
        let read = ["Faible", "Moyen", "Élevé"].map(Effort::from_setting);
        assert_eq!(read, [Some(Low), Some(Medium), Some(High)]);
        for none in ["Auto", "", "Max", "high"] {
            assert_eq!(Effort::from_setting(none), None, "{none:?}");
        }
    }

    #[test]
    fn a_model_accepts_the_levels_its_provider_knows() {
        let all = [Low, Medium, High];
        for (provider, model, levels) in [
            (ProviderKind::Anthropic, "claude-sonnet-5-5", &all[..]),
            (ProviderKind::Anthropic, "claude-opus-4-8", &all),
            (ProviderKind::Anthropic, "claude-opus-4-5-20251101", &all),
            (ProviderKind::Anthropic, "claude-haiku-4-5", &[]),
            (ProviderKind::Anthropic, "claude-sonnet-4-5-20250929", &[]),
            (ProviderKind::Anthropic, "claude-opus-4-20250514", &[]),
            (ProviderKind::Anthropic, "claude-3-7-sonnet-latest", &[]),
            (ProviderKind::OpenAi, "gpt-6-luna", &all),
            (ProviderKind::OpenAi, "gpt-4o", &[]),
            (ProviderKind::Google, "gemini-3.8-flash", &all),
            (ProviderKind::Google, "gemini-3.1-pro", &[Low, High]),
            (ProviderKind::Google, "gemini-3.1-pro-preview", &[Low, High]),
            (ProviderKind::Google, "gemini-2.0-flash", &[]),
            (ProviderKind::Mistral, "mistral-large-4-0", &all),
            (ProviderKind::Mistral, "mistral-medium-3.5", &[High]),
            (ProviderKind::Mistral, "mistral-vibe-cli-latest", &[High]),
            (ProviderKind::Mistral, "codestral-latest", &[]),
            (ProviderKind::OpenAiCompatible, "gpt-oss:20b", &[]),
        ] {
            assert_eq!(accepted(provider, model), levels, "{model}");
        }
    }
}
