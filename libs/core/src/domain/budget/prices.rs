use crate::domain::{provider::ProviderKind, run::step::Pricing};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PricedModel {
    pub pricing: Pricing,
    pub estimated: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PriceBook {
    entries: Vec<(ProviderKind, String, Pricing)>,
}

impl PriceBook {
    pub fn new(entries: Vec<(ProviderKind, String, Pricing)>) -> Self {
        Self { entries }
    }

    pub fn with_overrides(mut self, overrides: Vec<(ProviderKind, String, Pricing)>) -> Self {
        for (kind, model, pricing) in overrides {
            match self
                .entries
                .iter_mut()
                .find(|(entry_kind, entry_model, _)| *entry_kind == kind && *entry_model == model)
            {
                Some(entry) => entry.2 = pricing,
                None => self.entries.push((kind, model, pricing)),
            }
        }
        self
    }

    /// The model's own price; a model the book does not know is priced like
    /// the most expensive one it does, and flagged as estimated.
    pub fn price_of(&self, kind: ProviderKind, model: &str) -> PricedModel {
        let known = self
            .entries
            .iter()
            .find(|(entry_kind, entry_model, _)| *entry_kind == kind && entry_model == model);
        match known {
            Some((_, _, pricing)) => PricedModel {
                pricing: *pricing,
                estimated: false,
            },
            None => PricedModel {
                pricing: self.most_expensive(),
                estimated: true,
            },
        }
    }

    fn most_expensive(&self) -> Pricing {
        self.entries
            .iter()
            .map(|(_, _, pricing)| *pricing)
            .max_by_key(|pricing| {
                (
                    pricing.output_per_million_micros,
                    pricing.input_per_million_micros,
                )
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pricing(input: u64, output: u64) -> Pricing {
        Pricing {
            input_per_million_micros: input,
            output_per_million_micros: output,
        }
    }

    #[test]
    fn a_known_model_keeps_its_own_price() {
        let book = PriceBook::new(vec![
            (ProviderKind::Anthropic, "small".into(), pricing(1, 2)),
            (ProviderKind::OpenAi, "big".into(), pricing(10, 50)),
        ]);
        let small = book.price_of(ProviderKind::Anthropic, "small");
        assert_eq!(small.pricing, pricing(1, 2));
        assert!(!small.estimated);
    }

    #[test]
    fn an_unknown_model_costs_the_most_expensive_known_price() {
        let book = PriceBook::new(vec![
            (ProviderKind::Anthropic, "small".into(), pricing(1, 2)),
            (ProviderKind::OpenAi, "big".into(), pricing(10, 50)),
        ]);
        for (kind, model) in [
            (ProviderKind::Anthropic, "other"),
            (ProviderKind::OpenAiCompatible, "small"),
            (ProviderKind::OpenAi, "small"),
        ] {
            let priced = book.price_of(kind, model);
            assert_eq!(priced.pricing, pricing(10, 50), "{model}");
            assert!(priced.estimated);
        }
    }
}
