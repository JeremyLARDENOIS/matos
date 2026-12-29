use std::mem;

use matos_common::CoreError;
use matos_core::domain::{
    agent::SecretToken,
    provider::{ModelRef, ProviderAccess, ProviderKind},
    transcription::{
        AudioClip, SpeakerTurn, TranscriptionText,
        ports::{Transcriber, TranscriberFactory},
    },
};
use rig_reqwest::reqwest::{
    self, Body, StatusCode,
    multipart::{Form, Part},
};
use serde::Deserialize;
use serde_json::Value;

use crate::{
    client::{MISTRAL_BASE, OPENAI_BASE, http_client},
    error::RuntimeError,
    usage::truncate_chars,
};

const TIMEOUT_SECS: u64 = 300;
const ERROR_MAX_CHARS: usize = 200;
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
const UNREACHABLE: &str = "The transcription provider is unreachable.";
const UNREADABLE: &str = "The transcription provider response is unreadable.";

#[derive(Clone)]
pub struct RigTranscribers {
    http: reqwest::Client,
}

pub struct RigTranscriber {
    http: reqwest::Client,
    kind: ProviderKind,
    base_url: Option<String>,
    key: SecretToken,
}

impl RigTranscribers {
    pub fn new() -> Result<Self, RuntimeError> {
        Ok(Self {
            http: http_client(TIMEOUT_SECS)?,
        })
    }
}

impl TranscriberFactory for RigTranscribers {
    type Bound = RigTranscriber;

    fn bind(&self, access: &ProviderAccess) -> RigTranscriber {
        RigTranscriber {
            http: self.http.clone(),
            kind: access.kind,
            base_url: access.base_url.clone(),
            key: access.secret.clone(),
        }
    }
}

impl RigTranscriber {
    fn url(&self) -> Result<String, CoreError> {
        let base = self
            .base_url
            .as_deref()
            .map(|url| url.trim_end_matches('/'));
        match self.kind {
            ProviderKind::Mistral => Ok(format!(
                "{}/v1/audio/transcriptions",
                base.unwrap_or(MISTRAL_BASE)
            )),
            ProviderKind::OpenAi => Ok(format!(
                "{}/audio/transcriptions",
                base.unwrap_or(OPENAI_BASE)
            )),
            ProviderKind::OpenAiCompatible => base
                .map(|base| format!("{base}/audio/transcriptions"))
                .ok_or_else(|| {
                    CoreError::Invalid(
                        "the OpenAI-compatible provider has no base url configured".into(),
                    )
                }),
            ProviderKind::Anthropic => Err(CoreError::Invalid(
                "anthropic offers no transcription model".into(),
            )),
            ProviderKind::Google => Err(CoreError::Invalid(
                "google offers no transcription model".into(),
            )),
        }
    }
}

impl Transcriber for RigTranscriber {
    async fn transcribe(
        &self,
        model: &ModelRef,
        audio: AudioClip,
    ) -> Result<TranscriptionText, CoreError> {
        let url = self.url()?;
        let separates_voices = self.kind == ProviderKind::Mistral;
        let (mut status, mut body) = self.send(&url, model, &audio, separates_voices).await?;
        if separates_voices && refuses_an_option(status) {
            (status, body) = self.send(&url, model, &audio, false).await?;
        }
        if !status.is_success() {
            return Err(CoreError::Internal(failure(status, &body)));
        }
        serde_json::from_slice::<Answer>(&body)
            .ok()
            .and_then(Answer::into_text)
            .ok_or_else(|| CoreError::Internal(UNREADABLE.into()))
    }
}

impl RigTranscriber {
    async fn send(
        &self,
        url: &str,
        model: &ModelRef,
        audio: &AudioClip,
        separate_voices: bool,
    ) -> Result<(StatusCode, Vec<u8>), CoreError> {
        let length = audio.bytes.len() as u64;
        let file = Part::stream_with_length(Body::from(audio.bytes.clone()), length)
            .file_name(audio.file_name.clone())
            .mime_str(audio.mime.as_str())
            .map_err(|error| CoreError::Internal(format!("the audio type is invalid: {error}")))?;
        let mut form = Form::new().text("model", model.model.clone());
        if separate_voices {
            form = form
                .text("diarize", "true")
                .text("timestamp_granularities", "segment");
        }
        let form = form.part("file", file);
        let mut request = self.http.post(url).multipart(form);
        if !self.key.expose().is_empty() {
            request = request.bearer_auth(self.key.expose());
        }
        let mut response = request.send().await.map_err(|error| {
            tracing::warn!(error = %error.without_url(), "transcription provider unreachable");
            CoreError::Internal(UNREACHABLE.into())
        })?;
        let status = response.status();
        Ok((status, read_capped(&mut response).await?))
    }
}

fn refuses_an_option(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::BAD_REQUEST | StatusCode::UNPROCESSABLE_ENTITY
    )
}

#[derive(Deserialize)]
struct Answer {
    text: Option<String>,
    #[serde(default)]
    segments: Value,
}

#[derive(Deserialize)]
struct Segment {
    text: String,
    speaker_id: Option<SpeakerId>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum SpeakerId {
    Label(String),
    Number(u64),
}

impl SpeakerId {
    fn into_label(self) -> String {
        match self {
            Self::Label(label) => label,
            Self::Number(number) => number.to_string(),
        }
    }
}

impl Answer {
    fn into_text(self) -> Option<TranscriptionText> {
        let turns = turns_of(serde_json::from_value(self.segments).unwrap_or_default());
        let text = self.text.or_else(|| {
            let spoken: Vec<&str> = turns.iter().map(|turn| turn.text.as_str()).collect();
            (!spoken.is_empty()).then(|| spoken.join(" "))
        })?;
        Some(TranscriptionText { text, turns })
    }
}

fn turns_of(segments: Vec<Segment>) -> Vec<SpeakerTurn> {
    let mut turns: Vec<SpeakerTurn> = Vec::new();
    let mut unattributed = String::new();
    for segment in segments {
        let text = segment.text.trim();
        if text.is_empty() {
            continue;
        }
        let speaker = segment.speaker_id.map(SpeakerId::into_label);
        match (turns.last_mut(), speaker) {
            (Some(last), None) => append(&mut last.text, text),
            (Some(last), Some(speaker)) if last.speaker == speaker => append(&mut last.text, text),
            (None, None) => append(&mut unattributed, text),
            (_, Some(speaker)) => {
                let mut spoken = mem::take(&mut unattributed);
                append(&mut spoken, text);
                turns.push(SpeakerTurn {
                    speaker,
                    text: spoken,
                });
            }
        }
    }
    turns
}

fn append(spoken: &mut String, text: &str) {
    if !spoken.is_empty() {
        spoken.push(' ');
    }
    spoken.push_str(text);
}

async fn read_capped(response: &mut reqwest::Response) -> Result<Vec<u8>, CoreError> {
    let too_large = || CoreError::Internal("The provider response is too large.".into());
    if response
        .content_length()
        .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
    {
        return Err(too_large());
    }
    let mut body = Vec::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                    return Err(too_large());
                }
                body.extend_from_slice(&chunk);
            }
            Ok(None) => return Ok(body),
            Err(error) => {
                tracing::warn!(error = %error.without_url(), "transcription answer unreadable");
                return Err(CoreError::Internal(UNREADABLE.into()));
            }
        }
    }
}

fn failure(status: StatusCode, body: &[u8]) -> String {
    let detail = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| {
            value["error"]["message"]
                .as_str()
                .or_else(|| value["message"].as_str())
                .or_else(|| value["detail"].as_str())
                .map(|message| truncate_chars(message, ERROR_MAX_CHARS))
        });
    match detail {
        Some(detail) => format!("Le fournisseur de transcription a répondu {status} : {detail}"),
        None => format!("Le fournisseur de transcription a répondu {status}."),
    }
}
