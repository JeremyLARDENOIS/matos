use std::time::Duration;

use matos_common::CoreError;
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::domain::{
    agent::SecretToken,
    notification::{
        Message, WaitKind,
        slack::{APPROVE_ACTION, OPEN_ACTION, REFUSE_ACTION, SlackOutcome},
    },
};

pub const SLACK_API_BASE: &str = "https://slack.com/api";
pub const SLACK_HOOKS_ORIGIN: &str = "https://hooks.slack.com";
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap_or_default()
}

/// Slack's three control characters, escaped as Slack asks for any text.
pub fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn plain(text: &str) -> Value {
    json!({"type": "plain_text", "text": escape(text), "emoji": false})
}

pub fn absolute_link(console_url: &str, path: &str) -> String {
    format!("{}{path}", console_url.trim_end_matches('/'))
}

/// The `chat.postMessage` body of a message, as a direct message to `user`.
pub fn post_message_body(user: &str, message: &Message, console_url: &str) -> Value {
    let headline = format!("{} : {}", message.kind.sentence(), message.title);
    let mut blocks = vec![json!({"type": "section", "text": plain(&headline)})];
    if let Some(summary) = &message.summary {
        blocks.push(json!({"type": "section", "text": plain(summary)}));
    }
    let mut buttons = vec![json!({
        "type": "button",
        "action_id": OPEN_ACTION,
        "text": plain("Ouvrir"),
        "url": absolute_link(console_url, &message.link),
    })];
    if let (WaitKind::Approval, Some(approval_id)) = (message.kind, message.approval_id) {
        buttons.push(json!({
            "type": "button",
            "action_id": APPROVE_ACTION,
            "style": "primary",
            "text": plain("Approuver"),
            "value": approval_id.to_string(),
        }));
        buttons.push(json!({
            "type": "button",
            "action_id": REFUSE_ACTION,
            "style": "danger",
            "text": plain("Refuser"),
            "value": approval_id.to_string(),
        }));
    }
    blocks.push(json!({"type": "actions", "elements": buttons}));
    json!({
        "channel": user,
        "text": escape(&headline),
        "unfurl_links": false,
        "unfurl_media": false,
        "blocks": blocks,
    })
}

#[derive(Deserialize)]
struct SlackAnswer {
    ok: bool,
    error: Option<String>,
}

/// Posts direct messages as the Slack App's bot.
#[derive(Clone)]
pub struct SlackBot {
    http: reqwest::Client,
    token: SecretToken,
    api_base: String,
}

impl SlackBot {
    pub fn new(token: SecretToken) -> Self {
        Self::with_api_base(token, SLACK_API_BASE)
    }

    pub fn with_api_base(token: SecretToken, api_base: &str) -> Self {
        Self {
            http: http(),
            token,
            api_base: api_base.trim_end_matches('/').to_owned(),
        }
    }

    pub async fn post(
        &self,
        user: &str,
        message: &Message,
        console_url: &str,
    ) -> Result<(), CoreError> {
        let response = self
            .http
            .post(format!("{}/chat.postMessage", self.api_base))
            .bearer_auth(self.token.expose())
            .json(&post_message_body(user, message, console_url))
            .send()
            .await
            .map_err(|error| CoreError::Internal(format!("slack unreachable: {error}")))?;
        let status = response.status();
        if !status.is_success() {
            return Err(CoreError::Internal(format!("slack answered {status}")));
        }
        let answer: SlackAnswer = response
            .json()
            .await
            .map_err(|error| CoreError::Internal(format!("slack answer unreadable: {error}")))?;
        match answer {
            SlackAnswer { ok: true, .. } => Ok(()),
            SlackAnswer { error, .. } => Err(CoreError::Internal(format!(
                "slack refused the message: {}",
                error.as_deref().unwrap_or("unknown error")
            ))),
        }
    }
}

/// How Matos answers a click, through the interaction's `response_url`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlackReply {
    /// Replaces the message the buttons were on.
    Replace(String),
    /// Seen by the clicker only; the message stays.
    Ephemeral(String),
}

impl From<&SlackOutcome> for SlackReply {
    fn from(outcome: &SlackOutcome) -> Self {
        if outcome.replaces_message() {
            Self::Replace(outcome.text())
        } else {
            Self::Ephemeral(outcome.text())
        }
    }
}

impl SlackReply {
    pub fn body(&self) -> Value {
        match self {
            Self::Replace(text) => json!({
                "replace_original": true,
                "text": escape(text),
                "blocks": [{"type": "section", "text": plain(text)}],
            }),
            Self::Ephemeral(text) => json!({
                "response_type": "ephemeral",
                "replace_original": false,
                "text": escape(text),
            }),
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Replace(text) | Self::Ephemeral(text) => text,
        }
    }
}

/// What the interactions endpoint needs: the signing secret, and a client
/// that only ever answers Slack's own hooks.
#[derive(Clone)]
pub struct SlackInteractivity {
    http: reqwest::Client,
    signing_secret: SecretToken,
    hooks_origin: Url,
}

impl SlackInteractivity {
    pub fn new(signing_secret: SecretToken) -> Result<Self, CoreError> {
        Self::with_hooks_origin(signing_secret, SLACK_HOOKS_ORIGIN)
    }

    pub fn with_hooks_origin(signing_secret: SecretToken, origin: &str) -> Result<Self, CoreError> {
        let hooks_origin = Url::parse(origin)
            .map_err(|error| CoreError::Invalid(format!("slack hooks origin: {error}")))?;
        Ok(Self {
            http: http(),
            signing_secret,
            hooks_origin,
        })
    }

    pub fn signing_secret(&self) -> &[u8] {
        self.signing_secret.expose().as_bytes()
    }

    /// The response URL when it points at Slack's hooks, `None` otherwise:
    /// it comes from the request body.
    pub fn trusted_response_url(&self, response_url: &str) -> Option<Url> {
        let url = Url::parse(response_url).ok()?;
        (url.scheme() == self.hooks_origin.scheme()
            && url.host_str() == self.hooks_origin.host_str()
            && url.port_or_known_default() == self.hooks_origin.port_or_known_default()
            && url.username().is_empty()
            && url.password().is_none())
        .then_some(url)
    }

    pub async fn respond(&self, response_url: &str, reply: &SlackReply) -> Result<(), CoreError> {
        let url = self
            .trusted_response_url(response_url)
            .ok_or_else(|| CoreError::Invalid("the response url is not Slack's".into()))?;
        let response = self
            .http
            .post(url)
            .json(&reply.body())
            .send()
            .await
            .map_err(|error| CoreError::Internal(format!("slack unreachable: {error}")))?;
        let status = response.status();
        if status.is_success() {
            Ok(())
        } else {
            Err(CoreError::Internal(format!("slack answered {status}")))
        }
    }
}

#[cfg(test)]
mod tests {
    use uuid::Uuid;

    use super::*;
    use crate::infrastructure::authorization::fake_server::FakeServer;

    fn message(kind: WaitKind, summary: Option<&str>) -> Message {
        Message {
            kind,
            title: "Fix <!channel> & *bold*".into(),
            link: "/tasks/42".into(),
            summary: summary.map(str::to_owned),
            approval_id: Some(Uuid::nil()),
        }
    }

    fn buttons(body: &Value) -> Vec<(String, Option<String>)> {
        body["blocks"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|block| block["elements"].as_array().cloned().unwrap_or_default())
            .map(|button| {
                (
                    button["action_id"].as_str().unwrap().to_owned(),
                    button["value"].as_str().map(str::to_owned),
                )
            })
            .collect()
    }

    #[test]
    fn an_approval_has_open_approve_and_refuse_buttons() {
        let body = post_message_body(
            "U0123ABCD",
            &message(WaitKind::Approval, None),
            "https://matos.test/",
        );
        assert_eq!(body["channel"], "U0123ABCD");
        let nil = Some(Uuid::nil().to_string());
        assert_eq!(
            buttons(&body),
            [
                ("open".to_owned(), None),
                ("approve".to_owned(), nil.clone()),
                ("refuse".to_owned(), nil)
            ]
        );
        let open = &body["blocks"][1]["elements"][0];
        assert_eq!(open["url"], "https://matos.test/tasks/42");
        assert_eq!(open["text"]["text"], "Ouvrir");
        assert_eq!(
            body["blocks"][1]["elements"][1]["text"]["text"],
            "Approuver"
        );
        assert_eq!(body["blocks"][1]["elements"][2]["text"]["text"], "Refuser");
    }

    #[test]
    fn the_title_is_plain_escaped_text() {
        let body = post_message_body(
            "U0123ABCD",
            &message(WaitKind::Question, None),
            "https://matos.test",
        );
        let headline = &body["blocks"][0]["text"];
        assert_eq!(headline["type"], "plain_text");
        assert_eq!(
            headline["text"],
            "Un agent attend votre réponse : Fix &lt;!channel&gt; &amp; *bold*"
        );
        assert!(!body["text"].as_str().unwrap().contains('<'));
        assert_eq!(buttons(&body), [("open".to_owned(), None)]);
    }

    #[test]
    fn the_summary_appears_only_when_present() {
        let private =
            post_message_body("U1", &message(WaitKind::FailedRun, None), "https://m.test");
        assert_eq!(private["blocks"].as_array().unwrap().len(), 2);
        let shared = post_message_body(
            "U1",
            &message(WaitKind::FailedRun, Some("trace <x>")),
            "https://m.test",
        );
        assert_eq!(shared["blocks"].as_array().unwrap().len(), 3);
        assert_eq!(shared["blocks"][1]["text"]["text"], "trace &lt;x&gt;");
        assert_eq!(shared["blocks"][1]["text"]["type"], "plain_text");
    }

    #[tokio::test]
    async fn the_bot_posts_a_direct_message_with_its_token() {
        let server = FakeServer::start(vec![(
            "POST",
            "/api/chat.postMessage",
            200,
            r#"{"ok": true}"#.into(),
        )]);
        let bot = SlackBot::with_api_base(SecretToken::new("xoxb-1"), &server.url("/api"));
        bot.post(
            "U0123ABCD",
            &message(WaitKind::Approval, None),
            "https://m.test",
        )
        .await
        .unwrap();
        let sent = &server.requests()[0];
        assert_eq!(sent.header("authorization"), Some("Bearer xoxb-1"));
        let body: Value = serde_json::from_str(&sent.body).unwrap();
        assert_eq!(body["channel"], "U0123ABCD");
    }

    #[tokio::test]
    async fn a_refusal_from_slack_is_an_error() {
        let server = FakeServer::start(vec![(
            "POST",
            "/api/chat.postMessage",
            200,
            r#"{"ok": false, "error": "channel_not_found"}"#.into(),
        )]);
        let bot = SlackBot::with_api_base(SecretToken::new("xoxb-1"), &server.url("/api"));
        let refused = bot
            .post(
                "U0123ABCD",
                &message(WaitKind::Approval, None),
                "https://m.test",
            )
            .await
            .unwrap_err();
        assert!(refused.to_string().contains("channel_not_found"));
        let down = FakeServer::start(vec![("POST", "/api/chat.postMessage", 503, "{}".into())]);
        let bot = SlackBot::with_api_base(SecretToken::new("xoxb-1"), &down.url("/api"));
        assert!(
            bot.post(
                "U0123ABCD",
                &message(WaitKind::Approval, None),
                "https://m.test"
            )
            .await
            .is_err()
        );
    }

    #[test]
    fn an_outcome_replaces_the_message_only_once_decided() {
        assert_eq!(
            SlackReply::from(&SlackOutcome::AlreadyDecided),
            SlackReply::Replace(SlackOutcome::AlreadyDecided.text())
        );
        assert_eq!(
            SlackReply::from(&SlackOutcome::Unlinked),
            SlackReply::Ephemeral(SlackOutcome::Unlinked.text())
        );
    }

    #[test]
    fn only_slack_hooks_are_answered() {
        let slack = SlackInteractivity::new(SecretToken::new("s")).unwrap();
        assert!(
            slack
                .trusted_response_url("https://hooks.slack.com/actions/T1/2/abc")
                .is_some()
        );
        for untrusted in [
            "http://hooks.slack.com/actions/T1/2/abc",
            "https://hooks.slack.com.evil.test/actions",
            "https://evil.test/https://hooks.slack.com/",
            "https://user@hooks.slack.com/actions",
            "https://hooks.slack.com:8443/actions",
            "https://169.254.169.254/latest",
            "not a url",
        ] {
            assert!(
                slack.trusted_response_url(untrusted).is_none(),
                "{untrusted}"
            );
        }
    }

    #[tokio::test]
    async fn a_reply_replaces_the_message_or_stays_ephemeral() {
        let server = FakeServer::start(vec![("POST", "/actions/1", 200, "ok".into())]);
        let slack =
            SlackInteractivity::with_hooks_origin(SecretToken::new("s"), &server.url("")).unwrap();
        slack
            .respond(
                &server.url("/actions/1"),
                &SlackReply::Replace("Approuvé par Claire".into()),
            )
            .await
            .unwrap();
        slack
            .respond(
                &server.url("/actions/1"),
                &SlackReply::Ephemeral("compte non relié".into()),
            )
            .await
            .unwrap();
        let sent: Vec<Value> = server
            .requests()
            .iter()
            .map(|request| serde_json::from_str(&request.body).unwrap())
            .collect();
        assert_eq!(sent[0]["replace_original"], true);
        assert_eq!(sent[0]["text"], "Approuvé par Claire");
        assert_eq!(sent[1]["response_type"], "ephemeral");
        assert_eq!(sent[1]["replace_original"], false);
        assert!(
            slack
                .respond("https://evil.test/x", &SlackReply::Ephemeral("x".into()))
                .await
                .is_err()
        );
    }
}
