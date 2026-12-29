pub mod ports;

use matos_common::{CardId, RunId, TranscriptId};

/// A bearer token that never shows up in `Debug` output or logs.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretToken(String);

impl SecretToken {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for SecretToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SecretToken(***)")
    }
}

/// An action item the extractor found in a transcript. `quote` is copied
/// verbatim from the transcript; its position is located afterwards, never
/// trusted from the model.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExtractedAction {
    pub title: String,
    pub description: String,
    pub quote: String,
    pub owner: Option<String>,
    pub due: Option<String>,
    #[serde(default)]
    pub client_ref: Option<String>,
    #[serde(default)]
    pub project_ref: Option<String>,
}

/// An extracted action anchored in the transcript.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LocatedAction {
    pub action: ExtractedAction,
    /// Character offsets `[start, end)` of `action.quote` in the transcript body.
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Usage {
    pub model: String,
    /// Every input token, cached ones included.
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_creation_tokens: u64,
}

impl Usage {
    pub fn absorb(&mut self, other: &Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_creation_tokens += other.cache_creation_tokens;
        if !other.model.is_empty() {
            self.model.clone_from(&other.model);
        }
    }

    /// Cache reads cost 10 % of the input price and cache writes 125 %.
    pub fn cost_micros(
        &self,
        input_per_million_micros: u64,
        output_per_million_micros: u64,
    ) -> i64 {
        let cached = self
            .cache_read_tokens
            .saturating_add(self.cache_creation_tokens);
        let fresh = self.input_tokens.saturating_sub(cached);
        let input_hundredths = u128::from(fresh) * 100
            + u128::from(self.cache_read_tokens) * 10
            + u128::from(self.cache_creation_tokens) * 125;
        let cost = input_hundredths * u128::from(input_per_million_micros)
            + u128::from(self.output_tokens) * 100 * u128::from(output_per_million_micros);
        i64::try_from(cost / 100_000_000).unwrap_or(i64::MAX)
    }
}

#[cfg(test)]
mod usage_tests {
    use super::Usage;

    fn usage(input: u64, read: u64, creation: u64, output: u64) -> Usage {
        Usage {
            model: "m".into(),
            input_tokens: input,
            output_tokens: output,
            cache_read_tokens: read,
            cache_creation_tokens: creation,
        }
    }

    #[test]
    fn uncached_tokens_cost_the_full_price() {
        assert_eq!(usage(1_000_000, 0, 0, 1_000_000).cost_micros(3, 15), 18);
    }

    #[test]
    fn cache_reads_cost_a_tenth_and_cache_writes_a_quarter_more() {
        let cached = usage(3_000_000, 1_000_000, 1_000_000, 0);
        assert_eq!(cached.cost_micros(1_000, 0), 1_000 + 100 + 1_250);
    }

    #[test]
    fn absorbing_adds_the_cache_counters() {
        let mut total = usage(10, 4, 2, 1);
        total.absorb(&usage(5, 3, 1, 2));
        assert_eq!(
            (
                total.input_tokens,
                total.cache_read_tokens,
                total.cache_creation_tokens,
                total.output_tokens
            ),
            (15, 7, 3, 3)
        );
    }

    #[test]
    fn usage_stored_before_the_cache_counters_still_reads() {
        let stored: Usage =
            serde_json::from_str(r#"{"model":"m","input_tokens":3,"output_tokens":4}"#)
                .unwrap_or_default();
        assert_eq!((stored.input_tokens, stored.cache_read_tokens), (3, 0));
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judgement {
    pub same_task: bool,
    pub reason: String,
    pub usage: Usage,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extraction {
    pub actions: Vec<ExtractedAction>,
    pub usage: Usage,
}

/// An action the meeting mentioned again, found to be an existing card.
#[derive(Debug, Clone, PartialEq)]
pub struct DuplicateAction {
    pub action: LocatedAction,
    pub card_id: CardId,
    pub score: f32,
}

#[derive(Debug, Clone)]
pub struct WriteRequest {
    pub run_id: RunId,
    pub transcript_id: TranscriptId,
    /// When the meeting took place, if known: the reference to turn a stated
    /// deadline such as "vendredi" into a calendar date.
    pub meeting_date: Option<chrono::NaiveDate>,
    /// Only the new actions: the writer turns these into cards.
    pub actions: Vec<LocatedAction>,
    /// Actions that already are a card: the code comments on that card, the
    /// model is not involved.
    pub duplicates: Vec<DuplicateAction>,
    /// Delegated token addressed to the Kanban MCP (`sub` = user, `act` = agent).
    pub mcp_token: SecretToken,
    /// W3C `traceparent` to forward to the MCP server.
    pub traceparent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ToolCall {
    pub tool: String,
    pub succeeded: bool,
    pub latency_ms: u64,
    /// What the tool returned, cut to a few hundred characters: a card id and
    /// title, or the error the agent saw.
    pub summary: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteReport {
    pub tool_calls: Vec<ToolCall>,
    pub usage: Usage,
}
