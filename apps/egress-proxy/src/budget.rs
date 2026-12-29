use std::{borrow::Cow, sync::Arc};

use axum::response::Response;
use matos_core::domain::{
    budget::{BudgetReservation, ReservationStatus, estimate, prices::PriceBook},
    execution::TaskGrant,
    provider::ProviderKind,
    run::step::Pricing,
};
use serde_json::Value;

use crate::{
    credentials::Credentials,
    error::{ErrorWire, ProxyError},
    forward,
    proxy::{Permit, Proxy},
    usage::{Framing, Tap},
};

pub const DEFAULT_MAX_OUTPUT_TOKENS: u32 = 16_000;
const TOKEN_CAPS: [&str; 3] = ["max_tokens", "max_output_tokens", "max_completion_tokens"];

fn wire_of(kind: ProviderKind) -> ErrorWire {
    match kind {
        ProviderKind::Anthropic => ErrorWire::Anthropic,
        ProviderKind::Google => ErrorWire::Google,
        _ => ErrorWire::OpenAi,
    }
}

fn output_cap(body: &Value) -> u32 {
    let from_config = body
        .get("generationConfig")
        .and_then(|config| config.get("maxOutputTokens"));
    TOKEN_CAPS
        .iter()
        .filter_map(|field| body.get(*field))
        .chain(from_config)
        .find_map(Value::as_u64)
        .map_or(DEFAULT_MAX_OUTPUT_TOKENS, |tokens| {
            u32::try_from(tokens).unwrap_or(u32::MAX)
        })
}

pub fn estimate_micros(prices: &PriceBook, kind: ProviderKind, model: &str, body: &[u8]) -> i64 {
    let cap = serde_json::from_slice::<Value>(body)
        .map_or(DEFAULT_MAX_OUTPUT_TOKENS, |value| output_cap(&value));
    estimate(&prices.price_of(kind, model).pricing, body.len(), cap)
}

#[derive(Debug, Clone, Copy)]
pub struct Hold {
    reservation: BudgetReservation,
    kind: ProviderKind,
    pricing: Pricing,
}

async fn prices_of<'a, C: Credentials>(
    proxy: &'a Proxy<C>,
    grant: &TaskGrant,
) -> Cow<'a, PriceBook> {
    match proxy.credentials.model_prices(grant.organization_id).await {
        Ok(stored) if !stored.is_empty() => Cow::Owned(proxy.prices.clone().with_overrides(stored)),
        Ok(_) => Cow::Borrowed(&proxy.prices),
        Err(error) => {
            tracing::warn!(run_id = %grant.run_id, %error, "reading the stored model prices failed");
            Cow::Borrowed(&proxy.prices)
        }
    }
}

/// Holds the call's estimated cost before it leaves: a refusal answers 402
/// and an unreachable budget check refuses too, never relays unchecked.
pub async fn hold<C: Credentials>(
    proxy: &Proxy<C>,
    grant: &TaskGrant,
    kind: ProviderKind,
    body: &[u8],
) -> Result<Hold, ProxyError> {
    let prices = prices_of(proxy, grant).await;
    let pricing = prices.price_of(kind, &grant.model).pricing;
    let micros = estimate_micros(&prices, kind, &grant.model, body);
    match proxy
        .credentials
        .reserve(grant.run_id, grant.organization_id, micros)
        .await
    {
        Ok(reservation) if reservation.status == ReservationStatus::Refused => {
            Err(ProxyError::BudgetSpent {
                run_id: grant.run_id,
                wire: wire_of(kind),
            })
        }
        Ok(reservation) => Ok(Hold {
            reservation,
            kind,
            pricing,
        }),
        Err(error) => {
            tracing::error!(run_id = %grant.run_id, %error, "reserving the call failed");
            Err(ProxyError::BudgetUnavailable {
                run_id: grant.run_id,
            })
        }
    }
}

pub fn relay<C: Credentials>(
    proxy: &Arc<Proxy<C>>,
    hold: Hold,
    upstream: reqwest::Response,
    permit: Permit,
) -> Response {
    if !upstream.status().is_success() {
        return forward::relay(upstream, permit);
    }
    let content_type = upstream
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let tap = Tap::new(hold.kind, Framing::of(content_type));
    let proxy = Arc::clone(proxy);
    forward::relay_metered(upstream, permit, tap, move |usage| {
        let actual = hold.pricing.cost_micros_cached(&usage);
        tokio::spawn(async move {
            if let Err(error) = proxy.credentials.settle(hold.reservation, actual).await {
                tracing::warn!(%error, "settling the reservation failed, the estimate stays held");
            }
        });
    })
}

#[cfg(test)]
mod tests {
    use matos_core::domain::run::step::Pricing;
    use serde_json::json;

    use super::*;

    const PRICES: [(ProviderKind, &str, u64, u64); 4] = [
        (ProviderKind::Anthropic, "a", 1_000_000, 5_000_000),
        (ProviderKind::OpenAi, "o", 2_000_000, 10_000_000),
        (ProviderKind::Google, "g", 1_500_000, 7_500_000),
        (ProviderKind::Mistral, "m", 700_000, 2_100_000),
    ];

    fn book() -> PriceBook {
        PriceBook::new(
            PRICES
                .iter()
                .map(|(kind, model, input, output)| {
                    (
                        *kind,
                        (*model).to_owned(),
                        Pricing {
                            input_per_million_micros: *input,
                            output_per_million_micros: *output,
                        },
                    )
                })
                .collect(),
        )
    }

    fn check(kind: ProviderKind, model: &str, body: &Value, cap: u64) {
        let (_, _, input, output) = PRICES
            .iter()
            .copied()
            .find(|(price_kind, price_model, _, _)| *price_kind == kind && *price_model == model)
            .unwrap();
        let text = body.to_string();
        let cost = (text.len() as u64).div_ceil(4) * input + cap * output;
        assert_eq!(
            estimate_micros(&book(), kind, model, text.as_bytes()),
            i64::try_from(cost.div_ceil(1_000_000)).unwrap()
        );
    }

    #[test]
    fn anthropic_reads_max_tokens() {
        check(
            ProviderKind::Anthropic,
            "a",
            &json!({"model": "a", "max_tokens": 4000, "messages": []}),
            4000,
        );
    }

    #[test]
    fn openai_reads_max_output_tokens() {
        check(
            ProviderKind::OpenAi,
            "o",
            &json!({"model": "o", "max_output_tokens": 2500, "input": []}),
            2500,
        );
    }

    #[test]
    fn chat_completions_read_max_completion_tokens_and_max_tokens() {
        check(
            ProviderKind::Mistral,
            "m",
            &json!({"model": "m", "max_completion_tokens": 1200, "messages": []}),
            1200,
        );
        check(
            ProviderKind::Mistral,
            "m",
            &json!({"model": "m", "max_tokens": 900, "messages": []}),
            900,
        );
    }

    #[test]
    fn google_reads_generation_config() {
        check(
            ProviderKind::Google,
            "g",
            &json!({"contents": [], "generationConfig": {"maxOutputTokens": 800}}),
            800,
        );
    }

    #[test]
    fn an_absent_cap_is_sixteen_thousand_for_every_provider() {
        for (kind, model, _, _) in PRICES {
            check(
                kind,
                model,
                &json!({"messages": [], "contents": []}),
                16_000,
            );
        }
    }

    #[test]
    fn an_unreadable_body_is_estimated_with_the_default_cap() {
        let bytes = b"not json at all";
        let cost = (bytes.len() as u64).div_ceil(4) * 1_000_000 + 16_000 * 5_000_000;
        assert_eq!(
            estimate_micros(&book(), ProviderKind::Anthropic, "a", bytes),
            i64::try_from(cost.div_ceil(1_000_000)).unwrap()
        );
    }

    #[test]
    fn an_unknown_model_costs_the_dearest_known_price() {
        let body = json!({"max_tokens": 1000, "messages": []});
        let text = body.to_string();
        let cost = (text.len() as u64).div_ceil(4) * 2_000_000 + 1000 * 10_000_000;
        assert_eq!(
            estimate_micros(&book(), ProviderKind::Anthropic, "?", text.as_bytes()),
            i64::try_from(cost.div_ceil(1_000_000)).unwrap()
        );
    }
}
