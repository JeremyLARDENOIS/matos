use std::sync::LazyLock;

use matos_core::domain::{budget::prices::PriceBook, provider::ProviderKind, run::step::Pricing};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Price {
    pub input_per_mtok_micros: u64,
    pub output_per_mtok_micros: u64,
}

const CLAUDE: &[(&str, Price)] = &[
    (
        "claude-opus-5-5",
        Price {
            input_per_mtok_micros: 4_000_000,
            output_per_mtok_micros: 20_000_000,
        },
    ),
    (
        "claude-sonnet-5-5",
        Price {
            input_per_mtok_micros: 2_000_000,
            output_per_mtok_micros: 10_000_000,
        },
    ),
    (
        "claude-haiku-5-5",
        Price {
            input_per_mtok_micros: 100_000,
            output_per_mtok_micros: 500_000,
        },
    ),
    (
        "claude-fable-5-1",
        Price {
            input_per_mtok_micros: 10_000_000,
            output_per_mtok_micros: 50_000_000,
        },
    ),
];

const fn price(input_per_mtok_micros: u64, output_per_mtok_micros: u64) -> Price {
    Price {
        input_per_mtok_micros,
        output_per_mtok_micros,
    }
}

const OPENAI: &[(&str, Price)] = &[
    ("gpt-6.1-sol", price(2_000_000, 10_000_000)),
    ("gpt-6.1-terra", price(1_000_000, 5_000_000)),
    ("gpt-6-astra", price(10_000_000, 50_000_000)),
    ("gpt-6-sol", price(2_000_000, 10_000_000)),
    ("gpt-6-luna", price(100_000, 500_000)),
    ("gpt-5.6-sol", price(4_000_000, 20_000_000)),
    ("gpt-5.6-terra", price(2_000_000, 12_000_000)),
    ("gpt-5.6-luna", price(200_000, 1_200_000)),
    ("gpt-5.5", price(5_000_000, 30_000_000)),
];

const GOOGLE: &[(&str, Price)] = &[
    ("gemini-4-argon", price(4_000_000, 20_000_000)),
    ("gemini-3.8-flash", price(1_500_000, 7_500_000)),
    ("gemini-3.6-flash", price(1_500_000, 7_500_000)),
    ("gemini-3.1-pro", price(2_000_000, 12_000_000)),
];

const MISTRAL: &[(&str, Price)] = &[
    ("mistral-large-4-0", price(700_000, 2_100_000)),
    ("mistral-medium-3.5", price(1_500_000, 7_500_000)),
];

fn table(kind: ProviderKind) -> &'static [(&'static str, Price)] {
    match kind {
        ProviderKind::Anthropic => CLAUDE,
        ProviderKind::OpenAi => OPENAI,
        ProviderKind::Google => GOOGLE,
        ProviderKind::Mistral => MISTRAL,
        ProviderKind::OpenAiCompatible => &[],
    }
}

impl From<Price> for Pricing {
    fn from(price: Price) -> Self {
        Self {
            input_per_million_micros: price.input_per_mtok_micros,
            output_per_million_micros: price.output_per_mtok_micros,
        }
    }
}

impl From<Pricing> for Price {
    fn from(pricing: Pricing) -> Self {
        Self {
            input_per_mtok_micros: pricing.input_per_million_micros,
            output_per_mtok_micros: pricing.output_per_million_micros,
        }
    }
}

static BOOK: LazyLock<PriceBook> = LazyLock::new(price_book);

/// Every priced model with its provider: what the budget estimates a call with.
pub fn price_book() -> PriceBook {
    PriceBook::new(
        ProviderKind::ALL
            .into_iter()
            .flat_map(|kind| {
                table(kind)
                    .iter()
                    .map(move |(model, price)| (kind, (*model).to_owned(), Pricing::from(*price)))
            })
            .collect(),
    )
}

/// The price of a model, and whether it is an estimate: a model the tables do
/// not know costs what the most expensive known one does, never nothing.
pub(crate) fn price_of(kind: ProviderKind, model: &str) -> (Price, bool) {
    let priced = BOOK.price_of(kind, model);
    (Price::from(priced.pricing), priced.estimated)
}

/// Every model an executor runs on, with its price, for pricing the usage of
/// an execution.
pub fn executor_prices() -> Vec<(String, Pricing)> {
    CLAUDE
        .iter()
        .chain(OPENAI)
        .chain(GOOGLE)
        .chain(MISTRAL)
        .map(|(model, price)| {
            (
                (*model).to_owned(),
                Pricing {
                    input_per_million_micros: price.input_per_mtok_micros,
                    output_per_million_micros: price.output_per_mtok_micros,
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use matos_core::domain::execution::harness::{
        ANTIGRAVITY_MODELS, CODEX_MODELS, MISTRAL_VIBE_MODELS,
    };

    use super::*;

    #[test]
    fn claude_prices_are_per_million_tokens_in_micros() {
        let haiku = price_of(ProviderKind::Anthropic, "claude-haiku-5-5");
        assert_eq!(
            haiku,
            (
                Price {
                    input_per_mtok_micros: 100_000,
                    output_per_mtok_micros: 500_000
                },
                false
            )
        );
        assert_eq!(
            price_of(ProviderKind::Anthropic, "claude-opus-5-5")
                .0
                .output_per_mtok_micros,
            20_000_000
        );
    }

    #[test]
    fn executor_prices_cover_every_priced_model() {
        let prices = executor_prices();
        assert_eq!(
            prices.len(),
            CLAUDE.len() + OPENAI.len() + GOOGLE.len() + MISTRAL.len()
        );
        let sonnet = prices
            .iter()
            .find(|(model, _)| model == "claude-sonnet-5-5")
            .map(|(_, pricing)| *pricing);
        assert_eq!(
            sonnet,
            Some(Pricing {
                input_per_million_micros: 2_000_000,
                output_per_million_micros: 10_000_000
            })
        );
    }

    #[test]
    fn every_codex_model_has_a_price() {
        for model in CODEX_MODELS {
            assert!(!price_of(ProviderKind::OpenAi, model).1, "{model}");
        }
        assert_eq!(
            price_of(ProviderKind::OpenAi, "gpt-6-luna"),
            (price(100_000, 500_000), false)
        );
    }

    #[test]
    fn every_antigravity_model_has_a_price() {
        for (model, _) in ANTIGRAVITY_MODELS {
            assert!(!price_of(ProviderKind::Google, model).1, "{model}");
        }
    }

    #[test]
    fn every_mistral_vibe_model_has_a_price() {
        for (model, _) in MISTRAL_VIBE_MODELS {
            assert!(!price_of(ProviderKind::Mistral, model).1, "{model}");
        }
        assert_eq!(
            price_of(ProviderKind::Mistral, "mistral-medium-3.5"),
            (price(1_500_000, 7_500_000), false)
        );
    }

    #[test]
    fn an_unknown_model_or_provider_costs_the_most_expensive_known_price() {
        let dearest = price(10_000_000, 50_000_000);
        for (kind, model) in [
            (ProviderKind::Anthropic, "claude-haiku-5-5-20260101"),
            (ProviderKind::Mistral, "mistral-large-latest"),
            (ProviderKind::OpenAiCompatible, "claude-haiku-5-5"),
            (ProviderKind::OpenAiCompatible, "llama-local"),
        ] {
            assert_eq!(price_of(kind, model), (dearest, true), "{model}");
        }
    }

    #[test]
    fn the_book_lists_every_priced_model_under_its_provider() {
        let book = price_book();
        let known = book.price_of(ProviderKind::Google, "gemini-3.8-flash");
        assert!(!known.estimated);
        assert_eq!(known.pricing.output_per_million_micros, 7_500_000);
        assert!(
            book.price_of(ProviderKind::Google, "claude-haiku-5-5")
                .estimated
        );
    }
}
