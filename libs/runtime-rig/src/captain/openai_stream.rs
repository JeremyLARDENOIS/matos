use std::{borrow::Cow, collections::BTreeMap};

use base64::{Engine, engine::general_purpose::STANDARD};
use matos_common::CoreError;
use matos_core::domain::{
    agent::{SecretToken, Usage},
    conversation::turn::ToolSpec,
    integration::intervention::{ModelAttachment, ShownAs},
    provider::{ModelTarget, ProviderKind, effort::Effort},
};
use rig_reqwest::reqwest;
use serde_json::{Value, json};

use super::{
    driver::{Call, DeltaSink, ModelReply, ModelRequest, Msg, Provider},
    sse::{
        MAX_ERROR_BODY_BYTES, MAX_REPLY_BYTES, MAX_TOOL_JSON_BYTES, SseDecoder, overflow,
        read_capped_text,
    },
};
use crate::{anthropic::http_failure, refusal, usage::truncate_chars};

const DONE: &str = "[DONE]";
const ERROR_MAX_CHARS: usize = 300;

const GOOGLE_HOST: &str = "generativelanguage.googleapis.com";
const SKIP_SIGNATURE: &str = "skip_thought_signature_validator";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReplayDialect {
    Standard,
    Google,
}

impl ReplayDialect {
    pub(crate) fn of(url: &str) -> Self {
        match reqwest::Url::parse(url) {
            Ok(url) if url.host_str() == Some(GOOGLE_HOST) => Self::Google,
            _ => Self::Standard,
        }
    }
}

pub(crate) struct OpenAiStream {
    pub http: reqwest::Client,
    pub url: String,
    pub key: SecretToken,
    pub model: String,
    pub dialect: ReplayDialect,
    pub effort: Option<Effort>,
}

impl OpenAiStream {
    pub(crate) fn new(
        http: reqwest::Client,
        url: String,
        key: SecretToken,
        target: &ModelTarget,
    ) -> Self {
        Self {
            dialect: ReplayDialect::of(&url),
            http,
            url,
            key,
            model: target.model.model.clone(),
            effort: chat_effort(target),
        }
    }

    fn body(&self, request: &ModelRequest<'_>) -> Value {
        let mut body = body(&self.model, request, self.dialect);
        if let Some(effort) = self.effort {
            body["reasoning_effort"] = json!(effort.as_str());
        }
        body
    }
}

fn chat_effort(target: &ModelTarget) -> Option<Effort> {
    match target.model.provider {
        ProviderKind::Google | ProviderKind::Mistral => target.effort,
        ProviderKind::Anthropic | ProviderKind::OpenAi | ProviderKind::OpenAiCompatible => None,
    }
}

fn text_of(content: &Value) -> Cow<'_, str> {
    match content {
        Value::String(text) => Cow::Borrowed(text),
        Value::Array(chunks) => chunks
            .iter()
            .filter(|chunk| chunk["type"] == "text")
            .filter_map(|chunk| chunk["text"].as_str())
            .collect(),
        _ => Cow::Borrowed(""),
    }
}

fn replayed(call: &Call, dialect: ReplayDialect) -> Value {
    let mut entry = json!({
        "id": call.id,
        "type": "function",
        "function": { "name": call.name, "arguments": call.input.to_string() },
    });
    let signature = match (&call.signature, dialect) {
        (Some(signature), _) => Some(signature.as_str()),
        (None, ReplayDialect::Google) => Some(SKIP_SIGNATURE),
        (None, ReplayDialect::Standard) => None,
    };
    if let Some(signature) = signature {
        entry["extra_content"] = json!({ "google": { "thought_signature": signature } });
    }
    entry
}

fn file_part(file: &ModelAttachment) -> Value {
    let url = format!(
        "data:{};base64,{}",
        file.media_type,
        STANDARD.encode(&file.bytes)
    );
    match file.shown_as {
        ShownAs::Document => json!({
            "type": "file",
            "file": { "filename": "document.pdf", "file_data": url },
        }),
        ShownAs::Image => {
            json!({ "type": "image_url", "image_url": { "url": url } })
        }
    }
}

pub(crate) fn body(model: &str, request: &ModelRequest<'_>, dialect: ReplayDialect) -> Value {
    let mut messages = vec![json!({ "role": "system", "content": request.system })];
    for message in request.messages {
        match message {
            Msg::User(text) => messages.push(json!({ "role": "user", "content": text })),
            Msg::UserWithFiles { text, files } => {
                let mut parts: Vec<Value> = files.iter().map(file_part).collect();
                parts.push(json!({ "type": "text", "text": text }));
                messages.push(json!({ "role": "user", "content": parts }));
            }
            Msg::Assistant { text, calls } => {
                let mut entry = json!({
                    "role": "assistant",
                    "content": if text.is_empty() { Value::Null } else { json!(text) },
                });
                if !calls.is_empty() {
                    entry["tool_calls"] = json!(
                        calls
                            .iter()
                            .map(|call| replayed(call, dialect))
                            .collect::<Vec<_>>()
                    );
                }
                messages.push(entry);
            }
            Msg::Results(results) => {
                for result in results {
                    messages.push(json!({
                        "role": "tool",
                        "tool_call_id": result.id,
                        "content": result.content,
                    }));
                }
            }
        }
    }
    let mut body = json!({
        "model": model,
        "messages": messages,
        "max_tokens": request.max_tokens,
        "stream": true,
        "stream_options": { "include_usage": true },
    });
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools.iter().map(tool).collect::<Vec<_>>());
        body["tool_choice"] = json!("auto");
    }
    body
}

fn tool(spec: &ToolSpec) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": spec.name,
            "description": spec.description,
            "parameters": spec.parameters,
        },
    })
}

#[derive(Default)]
struct Pending {
    id: String,
    name: String,
    arguments: String,
    signature: Option<String>,
}

#[derive(Default)]
struct Assembly {
    reply: ModelReply,
    calls: BTreeMap<u64, Pending>,
    failure: Option<CoreError>,
}

impl Assembly {
    async fn on_event<D: DeltaSink>(&mut self, data: &str, deltas: &mut D) -> bool {
        if data.trim() == DONE {
            return false;
        }
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            return true;
        };
        if let Some(message) = event["error"]["message"].as_str() {
            self.failure = Some(CoreError::Internal(format!(
                "the language model call failed: {}",
                truncate_chars(message, ERROR_MAX_CHARS)
            )));
            return false;
        }
        if let Some(prompt) = event["usage"]["prompt_tokens"].as_u64() {
            self.reply.usage.input_tokens = prompt;
        }
        if let Some(completion) = event["usage"]["completion_tokens"].as_u64() {
            self.reply.usage.output_tokens = completion;
        }
        let delta = &event["choices"][0]["delta"];
        let text = text_of(&delta["content"]);
        if !text.is_empty() {
            self.reply.text.push_str(&text);
            if self.reply.text.len() > MAX_REPLY_BYTES {
                self.failure = Some(overflow("answer"));
                return false;
            }
            if !deltas.delta(&text).await {
                self.reply.stopped = true;
                return false;
            }
        }
        if let Some(calls) = delta["tool_calls"].as_array() {
            for call in calls {
                let index = call["index"].as_u64().unwrap_or(0);
                let pending = self.calls.entry(index).or_default();
                if let Some(id) = call["id"].as_str() {
                    pending.id = id.to_owned();
                }
                if let Some(signature) =
                    call["extra_content"]["google"]["thought_signature"].as_str()
                {
                    pending.signature = Some(signature.to_owned());
                }
                if let Some(name) = call["function"]["name"].as_str() {
                    pending.name.push_str(name);
                }
                if let Some(arguments) = call["function"]["arguments"].as_str() {
                    pending.arguments.push_str(arguments);
                    if pending.arguments.len() > MAX_TOOL_JSON_BYTES {
                        self.failure = Some(overflow("tool call"));
                        return false;
                    }
                }
            }
        }
        true
    }

    fn finish(mut self, model: &str) -> Result<ModelReply, CoreError> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        for (index, pending) in self.calls {
            let input = if pending.arguments.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&pending.arguments).unwrap_or(Value::Null)
            };
            let id = if pending.id.is_empty() {
                format!("call_{index}")
            } else {
                pending.id
            };
            self.reply.calls.push(Call {
                id,
                name: pending.name,
                input,
                signature: pending.signature,
            });
        }
        self.reply.usage = Usage {
            model: model.to_owned(),
            ..self.reply.usage
        };
        Ok(self.reply)
    }
}

impl Provider for OpenAiStream {
    async fn stream<D: DeltaSink>(
        &self,
        request: &ModelRequest<'_>,
        deltas: &mut D,
    ) -> Result<ModelReply, CoreError> {
        let mut call = self.http.post(&self.url).json(&self.body(request));
        if !self.key.expose().is_empty() {
            call = call.bearer_auth(self.key.expose());
        }
        let mut response = call.send().await.map_err(|error| {
            CoreError::Internal(format!(
                "the language model call failed: {}",
                error.without_url()
            ))
        })?;
        let status = response.status();
        if !status.is_success() {
            let text = read_capped_text(&mut response, MAX_ERROR_BODY_BYTES).await;
            return Err(http_failure(
                status.as_u16(),
                &text,
                refusal::retry_after(response.headers()),
            ));
        }
        let mut decoder = SseDecoder::default();
        let mut assembly = Assembly::default();
        'read: loop {
            match response.chunk().await {
                Ok(Some(chunk)) => {
                    for data in decoder.push(&chunk)? {
                        if !assembly.on_event(&data, deltas).await {
                            break 'read;
                        }
                    }
                }
                Ok(None) => {
                    if let Some(data) = decoder.finish() {
                        assembly.on_event(&data, deltas).await;
                    }
                    break;
                }
                Err(error) => {
                    return Err(CoreError::Internal(format!(
                        "the language model stream broke: {}",
                        error.without_url()
                    )));
                }
            }
        }
        assembly.finish(&self.model)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use bytes::Bytes;
    use matos_core::domain::{attachment::MediaType, provider::ModelRef};

    use super::*;
    use crate::captain::driver::ToolResult;

    struct Collect(String);

    impl DeltaSink for Collect {
        async fn delta(&mut self, text: &str) -> bool {
            self.0.push_str(text);
            true
        }
    }

    #[tokio::test]
    async fn text_fragmented_tool_calls_and_usage_are_assembled() {
        let events = [
            json!({"choices": [{"delta": {"role": "assistant", "content": "Je "}}]}),
            json!({"choices": [{"delta": {"content": "regarde."}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "call_a", "type": "function", "function": {"name": "search_cards", "arguments": ""}}]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "{\"query\":"}}]}}]}),
            json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "\"acme\"}"}}]}}]}),
            json!({"choices": [{"delta": {}, "finish_reason": "tool_calls"}]}),
            json!({"choices": [], "usage": {"prompt_tokens": 80, "completion_tokens": 12}}),
        ];
        let mut sink = Collect(String::new());
        let mut assembly = Assembly::default();
        for event in &events {
            assert!(assembly.on_event(&event.to_string(), &mut sink).await);
        }
        assert!(!assembly.on_event("[DONE]", &mut sink).await);

        let reply = assembly.finish("qwen").unwrap();

        assert_eq!(sink.0, "Je regarde.");
        assert_eq!(
            reply.calls,
            [Call {
                id: "call_a".into(),
                name: "search_cards".into(),
                input: json!({"query": "acme"}),
                signature: None,
            }]
        );
        assert_eq!(
            (reply.usage.input_tokens, reply.usage.output_tokens),
            (80, 12)
        );
    }

    #[tokio::test]
    async fn the_answer_of_a_reasoning_mistral_model_leaves_its_thinking_out() {
        let thinking =
            |text: &str| json!({"type": "thinking", "thinking": [{"type": "text", "text": text}]});
        let events = [
            json!({"choices": [{"delta": {"content": [thinking("Voyons")]}}]}),
            json!({"choices": [{"delta": {"content": [thinking("."), {"type": "text", "text": "Le devis"}]}}]}),
            json!({"choices": [{"delta": {"content": " est prêt."}}]}),
        ];
        let mut sink = Collect(String::new());
        let mut assembly = Assembly::default();
        for event in &events {
            assert!(assembly.on_event(&event.to_string(), &mut sink).await);
        }
        assert_eq!(sink.0, "Le devis est prêt.");
        assert_eq!(assembly.finish("m").unwrap().text, "Le devis est prêt.");
    }

    #[test]
    fn the_effort_goes_to_the_chat_endpoints_that_take_it_with_tools() {
        let request = ModelRequest {
            system: "s",
            messages: &[Msg::User("Bonjour".into())],
            tools: &[],
            max_tokens: 1,
        };
        let sent = |provider, effort| {
            let target = ModelTarget {
                model: ModelRef {
                    provider,
                    model: "m".into(),
                    key: None,
                },
                access: None,
                fallbacks: Vec::new(),
                effort,
            };
            OpenAiStream::new(
                reqwest::Client::new(),
                "http://localhost".into(),
                SecretToken::new("k"),
                &target,
            )
            .body(&request)["reasoning_effort"]
                .clone()
        };
        assert_eq!(sent(ProviderKind::Mistral, Some(Effort::High)), "high");
        assert_eq!(sent(ProviderKind::Google, Some(Effort::Low)), "low");
        assert_eq!(sent(ProviderKind::OpenAi, Some(Effort::High)), Value::Null);
        assert_eq!(sent(ProviderKind::Mistral, None), Value::Null);
    }

    #[tokio::test]
    async fn a_provider_error_event_fails_the_call() {
        let mut assembly = Assembly::default();
        let mut sink = Collect(String::new());
        assembly
            .on_event(
                &json!({"error": {"message": "quota exceeded"}}).to_string(),
                &mut sink,
            )
            .await;
        assert!(matches!(
            assembly.finish("m"),
            Err(CoreError::Internal(message)) if message.contains("quota")
        ));
    }

    #[test]
    fn files_go_to_an_openai_model_as_data_urls() {
        let messages = [Msg::UserWithFiles {
            text: "Carte".into(),
            files: vec![
                ModelAttachment::new(MediaType::Png, Bytes::from_static(b"\x89PNG")).unwrap(),
                ModelAttachment::new(MediaType::Pdf, Bytes::from_static(b"%PDF-")).unwrap(),
            ],
        }];
        let body = body(
            "m",
            &ModelRequest {
                system: "s",
                messages: &messages,
                tools: &[],
                max_tokens: 1,
            },
            ReplayDialect::Standard,
        );

        let content = &body["messages"][1]["content"];
        assert_eq!(
            content[0],
            json!({"type": "image_url", "image_url": {"url": "data:image/png;base64,iVBORw=="}})
        );
        assert_eq!(content[1]["type"], "file");
        assert_eq!(
            content[1]["file"]["file_data"],
            "data:application/pdf;base64,JVBERi0="
        );
        assert_eq!(content[2], json!({"type": "text", "text": "Carte"}));
    }

    #[test]
    fn the_request_replays_tool_calls_and_results_in_the_openai_shape() {
        let messages = [
            Msg::User("Bonjour".into()),
            Msg::Assistant {
                text: String::new(),
                calls: vec![Call {
                    id: "c1".into(),
                    name: "search_cards".into(),
                    input: json!({"query": "a"}),
                    signature: None,
                }],
            },
            Msg::Results(vec![ToolResult {
                id: "c1".into(),
                content: "[]".into(),
                is_error: false,
            }]),
        ];
        let tools = [ToolSpec {
            name: "search_cards".into(),
            description: "d".into(),
            parameters: json!({"type": "object"}),
        }];
        let body = body(
            "qwen",
            &ModelRequest {
                system: "s",
                messages: &messages,
                tools: &tools,
                max_tokens: 50,
            },
            ReplayDialect::Standard,
        );
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][2]["content"], Value::Null);
        assert_eq!(
            body["messages"][2]["tool_calls"][0]["function"]["arguments"],
            "{\"query\":\"a\"}"
        );
        assert_eq!(body["messages"][3]["role"], "tool");
        assert_eq!(body["messages"][3]["tool_call_id"], "c1");
        assert_eq!(body["tools"][0]["function"]["name"], "search_cards");
        assert_eq!(body["stream_options"]["include_usage"], true);
        assert!(body["messages"][2]["tool_calls"][0]["extra_content"].is_null());
    }

    fn replay_body(signature: Option<&str>, dialect: ReplayDialect) -> Value {
        let messages = [Msg::Assistant {
            text: String::new(),
            calls: vec![Call {
                id: "c1".into(),
                name: "n".into(),
                input: json!({}),
                signature: signature.map(str::to_owned),
            }],
        }];
        body(
            "m",
            &ModelRequest {
                system: "s",
                messages: &messages,
                tools: &[],
                max_tokens: 1,
            },
            dialect,
        )
    }

    #[test]
    fn google_replays_the_dummy_signature_when_none_was_captured() {
        let body = replay_body(None, ReplayDialect::Google);
        assert_eq!(
            body["messages"][1]["tool_calls"][0]["extra_content"]["google"]["thought_signature"],
            SKIP_SIGNATURE
        );
    }

    #[test]
    fn a_captured_signature_is_replayed_verbatim_on_any_endpoint() {
        for dialect in [ReplayDialect::Google, ReplayDialect::Standard] {
            let body = replay_body(Some("sig=="), dialect);
            assert_eq!(
                body["messages"][1]["tool_calls"][0]["extra_content"]["google"]["thought_signature"],
                "sig=="
            );
        }
    }

    #[test]
    fn other_endpoints_get_no_signature_without_a_captured_one() {
        let body = replay_body(None, ReplayDialect::Standard);
        assert!(body["messages"][1]["tool_calls"][0]["extra_content"].is_null());
    }

    #[test]
    fn only_the_google_host_selects_the_google_dialect() {
        assert_eq!(
            ReplayDialect::of(
                "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions"
            ),
            ReplayDialect::Google
        );
        assert_eq!(
            ReplayDialect::of("https://api.openai.com/v1/chat/completions"),
            ReplayDialect::Standard
        );
        assert_eq!(
            ReplayDialect::of("https://evil.test/generativelanguage.googleapis.com"),
            ReplayDialect::Standard
        );
    }

    #[tokio::test]
    async fn a_streamed_signature_is_captured_on_its_call() {
        let mut sink = Collect(String::new());
        let mut assembly = Assembly::default();
        let event = json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "c", "function": {"name": "n", "arguments": "{}"}, "extra_content": {"google": {"thought_signature": "abc"}}}]}}]});
        assembly.on_event(&event.to_string(), &mut sink).await;
        let reply = assembly.finish("m").unwrap();
        assert_eq!(reply.calls[0].signature.as_deref(), Some("abc"));
    }

    #[tokio::test]
    async fn an_answer_past_512_kib_fails_the_turn() {
        let mut sink = Collect(String::new());
        let mut assembly = Assembly::default();
        let event = json!({"choices": [{"delta": {"content": "x".repeat(64 * 1024)}}]}).to_string();
        let mut stopped_at = None;
        for n in 0..10 {
            if !assembly.on_event(&event, &mut sink).await {
                stopped_at = Some(n);
                break;
            }
        }

        assert_eq!(stopped_at, Some(8));
        assert!(
            assembly
                .finish("m")
                .unwrap_err()
                .to_string()
                .contains("answer is too large")
        );
    }

    #[tokio::test]
    async fn tool_arguments_past_256_kib_fail_the_turn() {
        let mut sink = Collect(String::new());
        let mut assembly = Assembly::default();
        let event = json!({"choices": [{"delta": {"tool_calls": [{"index": 0, "id": "c", "function": {"name": "n", "arguments": "x".repeat(64 * 1024)}}]}}]}).to_string();
        let mut stopped_at = None;
        for n in 0..10 {
            if !assembly.on_event(&event, &mut sink).await {
                stopped_at = Some(n);
                break;
            }
        }

        assert_eq!(stopped_at, Some(4));
        assert!(
            assembly
                .finish("m")
                .unwrap_err()
                .to_string()
                .contains("tool call is too large")
        );
    }
}
