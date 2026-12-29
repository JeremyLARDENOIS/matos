use matos_core::domain::{provider::ProviderKind, run::step::CachedUsage};
use serde_json::Value;

const MAX_EVENT_BYTES: usize = 1 << 20;
const MAX_DOCUMENT_BYTES: usize = 8 << 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Framing {
    Events,
    Document,
}

impl Framing {
    pub fn of(content_type: Option<&str>) -> Self {
        match content_type {
            Some(value) if value.to_ascii_lowercase().contains("text/event-stream") => Self::Events,
            _ => Self::Document,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Counts {
    fresh_input: Option<u64>,
    cache_read: Option<u64>,
    cache_creation: Option<u64>,
    output: Option<u64>,
}

fn count(usage: &Value, field: &str) -> Option<u64> {
    usage.get(field).and_then(Value::as_u64)
}

fn first(usage: &Value, fields: [&str; 2]) -> Option<u64> {
    fields.iter().find_map(|field| count(usage, field))
}

impl Counts {
    fn anthropic(&mut self, usage: Option<&Value>) {
        let Some(usage) = usage.filter(|usage| usage.is_object()) else {
            return;
        };
        self.fresh_input = count(usage, "input_tokens").or(self.fresh_input);
        self.cache_read = count(usage, "cache_read_input_tokens").or(self.cache_read);
        self.cache_creation = count(usage, "cache_creation_input_tokens").or(self.cache_creation);
        self.output = count(usage, "output_tokens").or(self.output);
    }

    fn chat(&mut self, usage: Option<&Value>) {
        let Some(usage) = usage.filter(|usage| usage.is_object()) else {
            return;
        };
        self.fresh_input = first(usage, ["prompt_tokens", "input_tokens"]).or(self.fresh_input);
        self.output = first(usage, ["completion_tokens", "output_tokens"]).or(self.output);
    }

    fn google(&mut self, usage: Option<&Value>) {
        let Some(usage) = usage.filter(|usage| usage.is_object()) else {
            return;
        };
        self.fresh_input = count(usage, "promptTokenCount").or(self.fresh_input);
        let generated = count(usage, "candidatesTokenCount");
        let thought = count(usage, "thoughtsTokenCount");
        if generated.is_some() || thought.is_some() {
            self.output = Some(generated.unwrap_or(0) + thought.unwrap_or(0));
        }
    }

    fn settled(self) -> Option<CachedUsage> {
        Some(CachedUsage {
            fresh_input: self.fresh_input?,
            cache_read: self.cache_read.unwrap_or(0),
            cache_creation: self.cache_creation.unwrap_or(0),
            output: self.output?,
        })
    }
}

#[derive(Debug)]
pub struct Tap {
    kind: ProviderKind,
    framing: Framing,
    buffer: Vec<u8>,
    skipping: bool,
    overflowed: bool,
    ended: bool,
    failed: bool,
    counts: Counts,
}

impl Tap {
    pub fn new(kind: ProviderKind, framing: Framing) -> Self {
        Self {
            kind,
            framing,
            buffer: Vec::new(),
            skipping: false,
            overflowed: false,
            ended: false,
            failed: false,
            counts: Counts::default(),
        }
    }

    pub fn feed(&mut self, chunk: &[u8]) {
        match self.framing {
            Framing::Document => self.keep_document(chunk),
            Framing::Events => self.keep_events(chunk),
        }
    }

    pub fn finish(mut self) -> Option<CachedUsage> {
        match self.framing {
            Framing::Document if !self.overflowed => {
                let body = std::mem::take(&mut self.buffer);
                if let Ok(value) = serde_json::from_slice::<Value>(&body) {
                    match value {
                        Value::Array(items) => items.iter().for_each(|item| self.absorb(item)),
                        other => self.absorb(&other),
                    }
                }
            }
            Framing::Events if !self.skipping && !self.buffer.is_empty() => {
                let line = std::mem::take(&mut self.buffer);
                self.event(&line);
            }
            _ => {}
        }
        let unfinished =
            self.kind == ProviderKind::Anthropic && self.framing == Framing::Events && !self.ended;
        if self.failed || unfinished {
            return None;
        }
        self.counts.settled()
    }

    fn keep_document(&mut self, chunk: &[u8]) {
        if self.overflowed {
            return;
        }
        if self.buffer.len() + chunk.len() > MAX_DOCUMENT_BYTES {
            self.overflowed = true;
            self.buffer = Vec::new();
            return;
        }
        self.buffer.extend_from_slice(chunk);
    }

    fn keep_events(&mut self, chunk: &[u8]) {
        for piece in chunk.split_inclusive(|byte| *byte == b'\n') {
            let ends = piece.last() == Some(&b'\n');
            if self.skipping {
                self.skipping = !ends;
                continue;
            }
            if self.buffer.len() + piece.len() > MAX_EVENT_BYTES {
                self.buffer.clear();
                self.skipping = !ends;
                continue;
            }
            self.buffer.extend_from_slice(piece);
            if ends {
                let line = std::mem::take(&mut self.buffer);
                self.event(&line);
            }
        }
    }

    fn event(&mut self, line: &[u8]) {
        let Ok(text) = std::str::from_utf8(line) else {
            return;
        };
        let Some(data) = text.trim().strip_prefix("data:") else {
            return;
        };
        if let Ok(value) = serde_json::from_str::<Value>(data.trim()) {
            self.absorb(&value);
        }
    }

    fn absorb(&mut self, value: &Value) {
        match self.kind {
            ProviderKind::Anthropic => {
                match value.get("type").and_then(Value::as_str) {
                    Some("error") => self.failed = true,
                    Some("message_stop") => self.ended = true,
                    Some("message_delta")
                        if value
                            .get("delta")
                            .and_then(|delta| delta.get("stop_reason"))
                            .is_some_and(|reason| !reason.is_null()) =>
                    {
                        self.ended = true;
                    }
                    _ => {}
                }
                self.counts.anthropic(
                    value
                        .get("message")
                        .and_then(|message| message.get("usage")),
                );
                self.counts.anthropic(value.get("usage"));
            }
            ProviderKind::Google => {
                self.counts.google(value.get("usageMetadata"));
            }
            ProviderKind::OpenAi | ProviderKind::Mistral | ProviderKind::OpenAiCompatible => {
                self.counts.chat(value.get("usage"));
                self.counts
                    .chat(value.get("response").and_then(|inner| inner.get("usage")));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(kind: ProviderKind, framing: Framing, chunks: &[&[u8]]) -> Option<CachedUsage> {
        let mut tap = Tap::new(kind, framing);
        for chunk in chunks {
            tap.feed(chunk);
        }
        tap.finish()
    }

    fn usage(fresh_input: u64, output: u64) -> CachedUsage {
        CachedUsage {
            fresh_input,
            cache_read: 0,
            cache_creation: 0,
            output,
        }
    }

    #[test]
    fn anthropic_streams_report_input_at_the_start_and_output_at_the_end() {
        let stream = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":120,\"cache_read_input_tokens\":30,\"cache_creation_input_tokens\":10,\"output_tokens\":1}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"delta\":{\"text\":\"hi\"}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":45}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n",
        );
        assert_eq!(
            read(
                ProviderKind::Anthropic,
                Framing::Events,
                &[stream.as_bytes()]
            ),
            Some(CachedUsage {
                fresh_input: 120,
                cache_read: 30,
                cache_creation: 10,
                output: 45,
            })
        );
    }

    #[test]
    fn events_split_across_chunks_are_read_whole() {
        let stream = "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":7,\"output_tokens\":1}}}\n\ndata: {\"type\":\"message_delta\",\"usage\":{\"output_tokens\":9}}\n\ndata: {\"type\":\"message_stop\"}\n\n";
        let bytes = stream.as_bytes();
        for cut in 1..bytes.len() {
            assert_eq!(
                read(
                    ProviderKind::Anthropic,
                    Framing::Events,
                    &[&bytes[..cut], &bytes[cut..]]
                ),
                Some(usage(7, 9)),
                "cut at {cut}"
            );
        }
    }

    #[test]
    fn an_anthropic_document_reports_its_usage() {
        let body = br#"{"id":"m","usage":{"input_tokens":11,"output_tokens":22}}"#;
        assert_eq!(
            read(ProviderKind::Anthropic, Framing::Document, &[body]),
            Some(usage(11, 22))
        );
    }

    #[test]
    fn openai_responses_report_usage_in_the_completed_event() {
        let stream = concat!(
            "event: response.output_text.delta\n",
            "data: {\"type\":\"response.output_text.delta\",\"delta\":\"x\"}\n\n",
            "event: response.completed\n",
            "data: {\"type\":\"response.completed\",\"response\":{\"usage\":{\"input_tokens\":300,\"output_tokens\":80}}}\n\n",
        );
        assert_eq!(
            read(ProviderKind::OpenAi, Framing::Events, &[stream.as_bytes()]),
            Some(usage(300, 80))
        );
    }

    #[test]
    fn chat_streams_report_usage_in_the_last_chunk_and_skip_null_usage() {
        let stream = concat!(
            "data: {\"choices\":[{\"delta\":{\"content\":\"a\"}}],\"usage\":null}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":50,\"completion_tokens\":6,\"total_tokens\":56}}\n\n",
            "data: [DONE]\n\n",
        );
        for kind in [ProviderKind::Mistral, ProviderKind::OpenAi] {
            assert_eq!(
                read(kind, Framing::Events, &[stream.as_bytes()]),
                Some(usage(50, 6))
            );
        }
        let document = br#"{"choices":[],"usage":{"prompt_tokens":5,"completion_tokens":3}}"#;
        assert_eq!(
            read(ProviderKind::Mistral, Framing::Document, &[document]),
            Some(usage(5, 3))
        );
    }

    #[test]
    fn google_reports_prompt_candidates_and_thinking_tokens() {
        let stream = concat!(
            "data: {\"candidates\":[],\"usageMetadata\":{\"promptTokenCount\":40,\"candidatesTokenCount\":2}}\n\n",
            "data: {\"candidates\":[],\"usageMetadata\":{\"promptTokenCount\":40,\"candidatesTokenCount\":9,\"thoughtsTokenCount\":5}}\n\n",
        );
        assert_eq!(
            read(ProviderKind::Google, Framing::Events, &[stream.as_bytes()]),
            Some(usage(40, 14))
        );
        let array = br#"[{"usageMetadata":{"promptTokenCount":3}},{"usageMetadata":{"promptTokenCount":3,"candidatesTokenCount":4}}]"#;
        assert_eq!(
            read(ProviderKind::Google, Framing::Document, &[array]),
            Some(usage(3, 4))
        );
    }

    #[test]
    fn a_response_without_usage_reads_as_none() {
        assert_eq!(
            read(ProviderKind::Anthropic, Framing::Document, &[b"{}"]),
            None
        );
        assert_eq!(
            read(ProviderKind::OpenAi, Framing::Events, &[b"data: {}\n\n"]),
            None
        );
        assert_eq!(
            read(ProviderKind::Google, Framing::Document, &[b"not json"]),
            None
        );
        assert_eq!(
            read(
                ProviderKind::Anthropic,
                Framing::Events,
                &[b"data: {\"message\":{\"usage\":{\"input_tokens\":4}}}\n\n"]
            ),
            None,
            "an input without an output is not a usage"
        );
    }

    #[test]
    fn an_oversized_event_is_skipped_and_the_next_one_still_read() {
        let mut tap = Tap::new(ProviderKind::OpenAi, Framing::Events);
        tap.feed(b"data: ");
        let filler = vec![b'x'; MAX_EVENT_BYTES];
        tap.feed(&filler);
        tap.feed(b"\n");
        tap.feed(b"data: {\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":2}}\n\n");
        assert!(tap.buffer.len() <= MAX_EVENT_BYTES);
        assert_eq!(tap.finish(), Some(usage(1, 2)));
    }

    #[test]
    fn a_document_past_the_bound_is_not_kept() {
        let mut tap = Tap::new(ProviderKind::Anthropic, Framing::Document);
        let block = vec![b' '; MAX_DOCUMENT_BYTES / 2 + 1];
        tap.feed(&block);
        tap.feed(&block);
        assert!(tap.buffer.is_empty());
        assert_eq!(tap.finish(), None);
    }

    #[test]
    fn the_content_type_picks_the_framing() {
        assert_eq!(
            Framing::of(Some("text/event-stream; charset=utf-8")),
            Framing::Events
        );
        assert_eq!(Framing::of(Some("application/json")), Framing::Document);
        assert_eq!(Framing::of(None), Framing::Document);
    }

    #[test]
    fn an_anthropic_stream_that_errors_or_stops_early_settles_nothing() {
        let start = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":120,\"output_tokens\":1}}}\n\n";
        let error = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\"}}\n\n";
        assert_eq!(
            read(
                ProviderKind::Anthropic,
                Framing::Events,
                &[start.as_bytes(), error.as_bytes()]
            ),
            None
        );
        assert_eq!(
            read(
                ProviderKind::Anthropic,
                Framing::Events,
                &[start.as_bytes()]
            ),
            None
        );
    }

    #[test]
    fn an_anthropic_stream_ends_with_the_stop_reason_of_its_last_delta() {
        let stream = concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":7}}\n\n",
        );
        assert_eq!(
            read(
                ProviderKind::Anthropic,
                Framing::Events,
                &[stream.as_bytes()]
            ),
            Some(usage(10, 7))
        );
    }
}
