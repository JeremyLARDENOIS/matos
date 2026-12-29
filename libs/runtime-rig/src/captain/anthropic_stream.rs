use std::collections::BTreeMap;

use base64::{Engine, engine::general_purpose::STANDARD};
use matos_common::CoreError;
use matos_core::domain::{
    conversation::turn::ToolSpec,
    integration::intervention::{ModelAttachment, ShownAs},
    provider::{ModelTarget, effort::Effort},
};
use serde_json::{Value, json};

use super::{
    driver::{Call, DeltaSink, ModelReply, ModelRequest, Msg, Provider},
    sse::{
        MAX_ERROR_BODY_BYTES, MAX_REPLY_BYTES, MAX_TOOL_JSON_BYTES, SseDecoder, overflow,
        read_capped_text,
    },
};
use crate::{
    anthropic::{Api, http_failure, log_refusal, mark_cache_breakpoints, usage_of},
    refusal,
    usage::truncate_chars,
};

const ERROR_MAX_CHARS: usize = 300;

pub(crate) struct AnthropicStream {
    pub api: Api,
    pub model: String,
    pub effort: Option<Effort>,
}

impl AnthropicStream {
    pub(crate) fn new(api: Api, target: &ModelTarget) -> Self {
        Self {
            api,
            model: target.model.model.clone(),
            effort: target.effort,
        }
    }

    fn body(&self, request: &ModelRequest<'_>) -> Value {
        let mut body = body(&self.model, request);
        if let Some(effort) = self.effort {
            body["output_config"] = json!({ "effort": effort.as_str() });
        }
        body
    }
}

pub(crate) fn body(model: &str, request: &ModelRequest<'_>) -> Value {
    let mut body = json!({
        "model": model,
        "max_tokens": request.max_tokens,
        "system": request.system,
        "messages": request.messages.iter().map(message).collect::<Vec<_>>(),
        "stream": true,
    });
    if !request.tools.is_empty() {
        body["tools"] = json!(request.tools.iter().map(tool).collect::<Vec<_>>());
        body["tool_choice"] = json!({ "type": "auto" });
    }
    mark_cache_breakpoints(&mut body);
    body
}

fn tool(spec: &ToolSpec) -> Value {
    json!({
        "name": spec.name,
        "description": spec.description,
        "input_schema": spec.parameters,
    })
}

fn file_block(file: &ModelAttachment) -> Value {
    let kind = match file.shown_as {
        ShownAs::Document => "document",
        ShownAs::Image => "image",
    };
    json!({
        "type": kind,
        "source": {
            "type": "base64",
            "media_type": file.media_type,
            "data": STANDARD.encode(&file.bytes),
        },
    })
}

fn message(message: &Msg) -> Value {
    match message {
        Msg::User(text) => json!({ "role": "user", "content": text }),
        Msg::UserWithFiles { text, files } => {
            let mut blocks: Vec<Value> = files.iter().map(file_block).collect();
            blocks.push(json!({ "type": "text", "text": text }));
            json!({ "role": "user", "content": blocks })
        }
        Msg::Assistant { text, calls } => {
            let mut blocks = Vec::new();
            if !text.is_empty() {
                blocks.push(json!({ "type": "text", "text": text }));
            }
            blocks.extend(calls.iter().map(|call| {
                json!({ "type": "tool_use", "id": call.id, "name": call.name, "input": call.input })
            }));
            json!({ "role": "assistant", "content": blocks })
        }
        Msg::Results(results) => json!({
            "role": "user",
            "content": results.iter().map(|result| json!({
                "type": "tool_result",
                "tool_use_id": result.id,
                "content": result.content,
                "is_error": result.is_error,
            })).collect::<Vec<_>>(),
        }),
    }
}

#[derive(Default)]
struct Pending {
    id: String,
    name: String,
    json: String,
}

#[derive(Default)]
struct Assembly {
    reply: ModelReply,
    blocks: BTreeMap<u64, Pending>,
    failure: Option<CoreError>,
}

impl Assembly {
    async fn on_event<D: DeltaSink>(&mut self, data: &str, deltas: &mut D) -> bool {
        let Ok(event) = serde_json::from_str::<Value>(data) else {
            return true;
        };
        let index = event["index"].as_u64().unwrap_or(0);
        match event["type"].as_str().unwrap_or_default() {
            "message_start" => {
                self.reply.usage = usage_of("", &event["message"]["usage"]);
            }
            "content_block_start" => {
                let block = &event["content_block"];
                if block["type"] == "tool_use" {
                    self.blocks.insert(
                        index,
                        Pending {
                            id: block["id"].as_str().unwrap_or_default().to_owned(),
                            name: block["name"].as_str().unwrap_or_default().to_owned(),
                            json: String::new(),
                        },
                    );
                }
            }
            "content_block_delta" => {
                let delta = &event["delta"];
                match delta["type"].as_str().unwrap_or_default() {
                    "text_delta" => {
                        let text = delta["text"].as_str().unwrap_or_default();
                        self.reply.text.push_str(text);
                        if self.reply.text.len() > MAX_REPLY_BYTES {
                            self.failure = Some(overflow("answer"));
                            return false;
                        }
                        if !text.is_empty() && !deltas.delta(text).await {
                            self.reply.stopped = true;
                            return false;
                        }
                    }
                    "input_json_delta" => {
                        if let Some(pending) = self.blocks.get_mut(&index) {
                            pending
                                .json
                                .push_str(delta["partial_json"].as_str().unwrap_or_default());
                            if pending.json.len() > MAX_TOOL_JSON_BYTES {
                                self.failure = Some(overflow("tool call"));
                                return false;
                            }
                        }
                    }
                    _ => {}
                }
            }
            "message_delta" => {
                let usage = &event["usage"];
                if usage.get("input_tokens").is_some() {
                    let output = self.reply.usage.output_tokens;
                    self.reply.usage = usage_of("", usage);
                    if usage.get("output_tokens").is_none() {
                        self.reply.usage.output_tokens = output;
                    }
                } else if let Some(output) = usage["output_tokens"].as_u64() {
                    self.reply.usage.output_tokens = output;
                }
            }
            "error" => {
                let message = event["error"]["message"]
                    .as_str()
                    .unwrap_or("unknown error");
                self.failure = Some(CoreError::Internal(format!(
                    "the language model call failed: {message}"
                )));
                return false;
            }
            _ => {}
        }
        true
    }

    fn finish(mut self, model: &str) -> Result<ModelReply, CoreError> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        for pending in self.blocks.into_values() {
            let input = if pending.json.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&pending.json).unwrap_or(Value::Null)
            };
            self.reply.calls.push(Call {
                id: pending.id,
                name: pending.name,
                input,
                signature: None,
            });
        }
        self.reply.usage.model = model.to_owned();
        Ok(self.reply)
    }
}

impl Provider for AnthropicStream {
    async fn stream<D: DeltaSink>(
        &self,
        request: &ModelRequest<'_>,
        deltas: &mut D,
    ) -> Result<ModelReply, CoreError> {
        let mut response = self
            .api
            .messages_request()
            .json(&self.body(request))
            .send()
            .await
            .map_err(|error| {
                CoreError::Internal(format!(
                    "the language model call failed: {}",
                    truncate_chars(&error.without_url().to_string(), ERROR_MAX_CHARS)
                ))
            })?;
        let status = response.status();
        if !status.is_success() {
            let text = read_capped_text(&mut response, MAX_ERROR_BODY_BYTES).await;
            log_refusal(
                response.headers(),
                status.as_u16(),
                &self.model,
                self.api.key().expose(),
                &text,
            );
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
                        truncate_chars(&error.without_url().to_string(), ERROR_MAX_CHARS)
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
    use matos_core::domain::{agent::SecretToken, attachment::MediaType};

    use super::*;
    use crate::captain::driver::ToolResult;

    struct Collect(String, bool);

    impl DeltaSink for Collect {
        async fn delta(&mut self, text: &str) -> bool {
            self.0.push_str(text);
            self.1
        }
    }

    fn data(events: &[Value]) -> Vec<String> {
        events.iter().map(Value::to_string).collect()
    }

    #[tokio::test]
    async fn text_tool_input_and_usage_are_assembled_from_the_stream() {
        let events = data(&[
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 25, "output_tokens": 1}}}),
            json!({"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Je cherche"}}),
            json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": " Acme."}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "toolu_1", "name": "search_cards", "input": {}}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": "{\"query\":"}}),
            json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": "\"acme\"}"}}),
            json!({"type": "content_block_stop", "index": 1}),
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage": {"output_tokens": 42}}),
            json!({"type": "message_stop"}),
        ]);
        let mut sink = Collect(String::new(), true);
        let mut assembly = Assembly::default();
        for event in &events {
            assert!(assembly.on_event(event, &mut sink).await);
        }

        let reply = assembly.finish("claude-sonnet-5-5").unwrap();

        assert_eq!(sink.0, "Je cherche Acme.");
        assert_eq!(reply.text, "Je cherche Acme.");
        assert_eq!(
            reply.calls,
            [Call {
                id: "toolu_1".into(),
                name: "search_cards".into(),
                input: json!({"query": "acme"}),
                signature: None,
            }]
        );
        assert_eq!(
            (reply.usage.input_tokens, reply.usage.output_tokens),
            (25, 42)
        );
        assert_eq!(reply.usage.model, "claude-sonnet-5-5");
    }

    #[tokio::test]
    async fn cache_counters_from_the_stream_are_counted_as_input() {
        let events = data(&[
            json!({"type": "message_start", "message": {"usage": {"input_tokens": 5, "cache_read_input_tokens": 800, "cache_creation_input_tokens": 0, "output_tokens": 1}}}),
            json!({"type": "message_delta", "delta": {"stop_reason": "end_turn"}, "usage": {"input_tokens": 5, "cache_read_input_tokens": 800, "cache_creation_input_tokens": 200, "output_tokens": 9}}),
        ]);
        let mut sink = Collect(String::new(), true);
        let mut assembly = Assembly::default();
        for event in &events {
            assert!(assembly.on_event(event, &mut sink).await);
        }

        let reply = assembly.finish("claude-sonnet-5-5").unwrap();

        assert_eq!(
            (
                reply.usage.input_tokens,
                reply.usage.cache_read_tokens,
                reply.usage.cache_creation_tokens,
                reply.usage.output_tokens
            ),
            (1_005, 800, 200, 9)
        );
    }

    #[test]
    fn the_stream_body_marks_the_system_prompt_and_the_last_message_for_caching() {
        let request = ModelRequest {
            system: "rules",
            messages: &[],
            tools: &[],
            max_tokens: 10,
        };
        let body = body("m", &request);
        assert_eq!(
            body["system"][0]["cache_control"],
            json!({"type": "ephemeral"})
        );
    }

    #[tokio::test]
    async fn a_gone_listener_stops_the_assembly_and_marks_the_reply_stopped() {
        let mut sink = Collect(String::new(), false);
        let mut assembly = Assembly::default();
        let keep_going = assembly
            .on_event(
                &json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "Bon"}}).to_string(),
                &mut sink,
            )
            .await;
        assert!(!keep_going);
        let reply = assembly.finish("m").unwrap();
        assert!(reply.stopped);
        assert_eq!(reply.text, "Bon");
    }

    #[tokio::test]
    async fn an_error_event_fails_the_call_with_its_message() {
        let mut sink = Collect(String::new(), true);
        let mut assembly = Assembly::default();
        assembly
            .on_event(
                &json!({"type": "error", "error": {"type": "overloaded_error", "message": "Overloaded"}}).to_string(),
                &mut sink,
            )
            .await;
        let error = assembly.finish("m").unwrap_err();
        assert!(matches!(error, CoreError::Internal(message) if message.contains("Overloaded")));
    }

    #[test]
    fn the_request_carries_tool_blocks_results_and_no_sampling_parameters() {
        let messages = [
            Msg::User("Bonjour".into()),
            Msg::Assistant {
                text: String::new(),
                calls: vec![Call {
                    id: "t1".into(),
                    name: "search_cards".into(),
                    input: json!({"query": "a"}),
                    signature: None,
                }],
            },
            Msg::Results(vec![ToolResult {
                id: "t1".into(),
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
            "claude-sonnet-5-5",
            &ModelRequest {
                system: "s",
                messages: &messages,
                tools: &tools,
                max_tokens: 100,
            },
        );
        assert_eq!(body["stream"], true);
        assert_eq!(body["tool_choice"], json!({"type": "auto"}));
        assert_eq!(body["messages"][1]["content"][0]["type"], "tool_use");
        assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "t1");
        assert_eq!(body["tools"][0]["input_schema"], json!({"type": "object"}));
        for forbidden in ["temperature", "top_p", "top_k", "thinking"] {
            assert!(body.get(forbidden).is_none(), "{forbidden}");
        }
        let without = super::body(
            "m",
            &ModelRequest {
                system: "s",
                messages: &messages[..1],
                tools: &[],
                max_tokens: 1,
            },
        );
        assert!(without.get("tools").is_none() && without.get("tool_choice").is_none());
    }

    fn with_files(files: Vec<ModelAttachment>) -> Value {
        let messages = [Msg::UserWithFiles {
            text: "Carte : le devis".into(),
            files,
        }];
        body(
            "claude-sonnet-5-5",
            &ModelRequest {
                system: "s",
                messages: &messages,
                tools: &[],
                max_tokens: 1,
            },
        )
    }

    #[test]
    fn an_image_goes_to_the_model_as_a_base64_image_block() {
        let body = with_files(vec![
            ModelAttachment::new(MediaType::Png, Bytes::from_static(b"\x89PNG")).unwrap(),
        ]);

        let content = &body["messages"][0]["content"];
        assert_eq!(
            content[0],
            json!({
                "type": "image",
                "source": {"type": "base64", "media_type": "image/png", "data": "iVBORw=="},
            })
        );
        assert_eq!(
            content[1],
            json!({"type": "text", "text": "Carte : le devis", "cache_control": {"type": "ephemeral"}})
        );
    }

    #[test]
    fn a_pdf_goes_to_the_model_as_a_base64_document_block() {
        let body = with_files(vec![
            ModelAttachment::new(MediaType::Pdf, Bytes::from_static(b"%PDF-")).unwrap(),
            ModelAttachment::new(MediaType::Webp, Bytes::from_static(b"RIFF")).unwrap(),
        ]);

        let content = &body["messages"][0]["content"];
        assert_eq!(
            content[0],
            json!({
                "type": "document",
                "source": {"type": "base64", "media_type": "application/pdf", "data": "JVBERi0="},
            })
        );
        assert_eq!(content[1]["type"], "image");
        assert_eq!(content[1]["source"]["media_type"], "image/webp");
        assert_eq!(content[2]["type"], "text");
    }

    #[test]
    fn a_message_without_files_stays_a_plain_string() {
        let messages = [Msg::User("Bonjour".into()), Msg::User("Merci".into())];
        let body = body(
            "m",
            &ModelRequest {
                system: "s",
                messages: &messages,
                tools: &[],
                max_tokens: 1,
            },
        );
        assert_eq!(body["messages"][0]["content"], "Bonjour");
    }

    #[test]
    fn the_effort_is_sent_only_when_there_is_one() {
        let request = ModelRequest {
            system: "s",
            messages: &[Msg::User("Bonjour".into())],
            tools: &[],
            max_tokens: 1,
        };
        let sent = |effort| {
            AnthropicStream {
                api: Api::new(
                    rig_reqwest::reqwest::Client::new(),
                    "http://localhost",
                    SecretToken::new("sk-ant-api03-test"),
                ),
                model: "claude-sonnet-5-5".into(),
                effort,
            }
            .body(&request)["output_config"]
                .clone()
        };
        assert_eq!(sent(Some(Effort::High)), json!({ "effort": "high" }));
        assert_eq!(sent(None), Value::Null);
    }

    #[tokio::test]
    async fn a_provider_refusal_of_a_file_comes_back_with_its_reason() {
        let app = axum::Router::new().route(
            "/v1/messages",
            axum::routing::post(|| async {
                (
                    axum::http::StatusCode::BAD_REQUEST,
                    json!({"type": "error", "error": {"type": "invalid_request_error", "message": "messages.0.content.0.document.source.base64.data: The PDF specified was not valid."}}).to_string(),
                )
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        let provider = AnthropicStream {
            api: Api::new(
                rig_reqwest::reqwest::Client::new(),
                &url,
                SecretToken::new("sk-ant-api03-test"),
            ),
            model: "claude-sonnet-5-5".into(),
            effort: None,
        };
        let messages = [Msg::UserWithFiles {
            text: "t".into(),
            files: vec![
                ModelAttachment::new(MediaType::Pdf, Bytes::from_static(b"%PDF-broken")).unwrap(),
            ],
        }];

        let error = provider
            .stream(
                &ModelRequest {
                    system: "s",
                    messages: &messages,
                    tools: &[],
                    max_tokens: 1,
                },
                &mut Collect(String::new(), true),
            )
            .await
            .unwrap_err();

        let CoreError::Invalid(message) = error else {
            panic!("invalid expected");
        };
        assert!(
            message.contains("the language model call returned 400"),
            "{message}"
        );
        assert!(
            message.contains("The PDF specified was not valid."),
            "{message}"
        );
    }

    #[tokio::test]
    async fn an_answer_past_512_kib_fails_the_turn() {
        let mut sink = Collect(String::new(), true);
        let mut assembly = Assembly::default();
        let chunk = "x".repeat(64 * 1024);
        let event = json!({"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": chunk}}).to_string();
        let mut stopped_at = None;
        for n in 0..10 {
            if !assembly.on_event(&event, &mut sink).await {
                stopped_at = Some(n);
                break;
            }
        }

        assert_eq!(stopped_at, Some(8));
        let error = assembly.finish("m").unwrap_err();
        assert!(error.to_string().contains("answer is too large"));
    }

    #[tokio::test]
    async fn tool_input_past_256_kib_fails_the_turn() {
        let mut sink = Collect(String::new(), true);
        let mut assembly = Assembly::default();
        assembly
            .on_event(
                &json!({"type": "content_block_start", "index": 1, "content_block": {"type": "tool_use", "id": "t", "name": "n", "input": {}}}).to_string(),
                &mut sink,
            )
            .await;
        let piece = json!({"type": "content_block_delta", "index": 1, "delta": {"type": "input_json_delta", "partial_json": "x".repeat(64 * 1024)}}).to_string();
        let mut stopped_at = None;
        for n in 0..10 {
            if !assembly.on_event(&piece, &mut sink).await {
                stopped_at = Some(n);
                break;
            }
        }

        assert_eq!(stopped_at, Some(4));
        let error = assembly.finish("m").unwrap_err();
        assert!(error.to_string().contains("tool call is too large"));
    }
}
