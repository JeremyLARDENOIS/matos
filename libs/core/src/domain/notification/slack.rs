use aws_lc_rs::hmac;
use chrono::{DateTime, Utc};
use matos_common::{ApprovalId, CoreError};
use serde::Deserialize;
use uuid::Uuid;

use super::valid_slack_user_id;
use crate::domain::approval::Verdict;

pub const SIGNATURE_MAX_AGE_SECS: i64 = 300;
pub const SIGNATURE_VERSION: &str = "v0";
pub const APPROVE_ACTION: &str = "approve";
pub const REFUSE_ACTION: &str = "refuse";
pub const OPEN_ACTION: &str = "open";
const SHA256_BYTES: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureError {
    Malformed,
    Stale,
    Mismatch,
}

fn base_string(timestamp: &str, body: &[u8]) -> Vec<u8> {
    let mut base = format!("{SIGNATURE_VERSION}:{timestamp}:").into_bytes();
    base.extend_from_slice(body);
    base
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(text.get(at..at + 2)?, 16).ok())
        .collect()
}

/// The `X-Slack-Signature` of a body sent at `timestamp`.
pub fn sign(secret: &[u8], timestamp: &str, body: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    let tag = hmac::sign(&key, &base_string(timestamp, body));
    format!("{SIGNATURE_VERSION}={}", hex(tag.as_ref()))
}

/// Checks a request comes from Slack: the HMAC-SHA256 of
/// `v0:{timestamp}:{body}` with the signing secret, compared in constant
/// time, on a request at most five minutes old.
pub fn verify_signature(
    secret: &[u8],
    timestamp: &str,
    body: &[u8],
    signature: &str,
    now: DateTime<Utc>,
) -> Result<(), SignatureError> {
    let sent: i64 = timestamp.parse().map_err(|_| SignatureError::Malformed)?;
    if (now.timestamp() - sent).abs() > SIGNATURE_MAX_AGE_SECS {
        return Err(SignatureError::Stale);
    }
    let tag = signature
        .strip_prefix("v0=")
        .and_then(unhex)
        .filter(|tag| tag.len() == SHA256_BYTES)
        .ok_or(SignatureError::Malformed)?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret);
    hmac::verify(&key, &base_string(timestamp, body), &tag).map_err(|_| SignatureError::Mismatch)
}

/// A member's click on Approuver or Refuser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlackDecision {
    pub user_id: String,
    pub approval_id: ApprovalId,
    pub verdict: Verdict,
    /// Where Slack takes the reply; untrusted until the responder checks it.
    pub response_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlackInteraction {
    Decide(SlackDecision),
    /// Anything else, such as the Ouvrir link button: acknowledged, no action.
    Ignored,
}

#[derive(Deserialize)]
struct RawPayload {
    #[serde(rename = "type")]
    kind: String,
    user: Option<RawUser>,
    #[serde(default)]
    actions: Vec<RawAction>,
    response_url: Option<String>,
}

#[derive(Deserialize)]
struct RawUser {
    id: String,
}

#[derive(Deserialize)]
struct RawAction {
    action_id: String,
    value: Option<String>,
}

fn invalid(reason: &str) -> CoreError {
    CoreError::Invalid(format!("slack interaction: {reason}"))
}

/// Reads the `payload` field of an interaction form.
pub fn parse_interaction(body: &[u8]) -> Result<SlackInteraction, CoreError> {
    let payload = url::form_urlencoded::parse(body)
        .find(|(key, _)| key == "payload")
        .map(|(_, value)| value)
        .ok_or_else(|| invalid("no payload"))?;
    let raw: RawPayload =
        serde_json::from_str(&payload).map_err(|_| invalid("unreadable payload"))?;
    if raw.kind != "block_actions" {
        return Ok(SlackInteraction::Ignored);
    }
    let Some(action) = raw.actions.first() else {
        return Ok(SlackInteraction::Ignored);
    };
    let verdict = match action.action_id.as_str() {
        APPROVE_ACTION => Verdict::Approve,
        REFUSE_ACTION => Verdict::Reject,
        _ => return Ok(SlackInteraction::Ignored),
    };
    let user_id = raw
        .user
        .map(|user| user.id)
        .filter(|id| valid_slack_user_id(id))
        .ok_or_else(|| invalid("no valid user"))?;
    let approval_id = action
        .value
        .as_deref()
        .and_then(|value| Uuid::parse_str(value).ok())
        .map(ApprovalId)
        .ok_or_else(|| invalid("no valid approval id"))?;
    let response_url = raw
        .response_url
        .filter(|url| !url.is_empty())
        .ok_or_else(|| invalid("no response url"))?;
    Ok(SlackInteraction::Decide(SlackDecision {
        user_id,
        approval_id,
        verdict,
        response_url,
    }))
}

/// How a click ended, as the clicker reads it in Slack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlackOutcome {
    Decided {
        verdict: Verdict,
        by: String,
    },
    Unlinked,
    UnknownApproval,
    /// The decision needs roles a Slack click does not carry.
    NeedsConsole,
    AlreadyDecided,
    Failed,
}

impl SlackOutcome {
    pub fn from_decision(result: Result<Verdict, &CoreError>, by: &str) -> Self {
        match result {
            Ok(verdict) => Self::Decided {
                verdict,
                by: by.to_owned(),
            },
            Err(CoreError::Forbidden { .. }) => Self::NeedsConsole,
            Err(CoreError::Conflict(_)) => Self::AlreadyDecided,
            Err(CoreError::NotFound) => Self::UnknownApproval,
            Err(_) => Self::Failed,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Self::Decided {
                verdict: Verdict::Approve,
                by,
            } => format!("Approuvé par {by}"),
            Self::Decided {
                verdict: Verdict::Reject,
                by,
            } => format!("Refusé par {by}"),
            Self::Unlinked => "Compte non relié : renseignez votre identifiant Slack dans les notifications de Matos.".into(),
            Self::UnknownApproval => "Validation introuvable dans votre organisation.".into(),
            Self::NeedsConsole => "Cette validation demande des droits que Slack ne transmet pas : décidez dans la console Matos.".into(),
            Self::AlreadyDecided => "Cette validation n'attend plus de décision.".into(),
            Self::Failed => "La décision n'a pas pu être enregistrée : réessayez depuis la console Matos.".into(),
        }
    }

    /// True when the reply replaces the message and its buttons; the other
    /// replies are shown to the clicker only.
    pub fn replaces_message(&self) -> bool {
        matches!(self, Self::Decided { .. } | Self::AlreadyDecided)
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use serde_json::json;

    use super::*;

    const SECRET: &[u8] = b"8f742231b10e8888abcd99yyyzzz85a5";

    fn form(payload: &serde_json::Value) -> Vec<u8> {
        url::form_urlencoded::Serializer::new(String::new())
            .append_pair("payload", &payload.to_string())
            .finish()
            .into_bytes()
    }

    fn click(action_id: &str, value: &str) -> serde_json::Value {
        json!({
            "type": "block_actions",
            "user": {"id": "U0123ABCD", "username": "claire"},
            "response_url": "https://hooks.slack.com/actions/T1/1/abc",
            "actions": [{"action_id": action_id, "value": value, "type": "button"}],
        })
    }

    #[test]
    fn slack_s_documented_example_verifies() {
        let body = b"token=xyzz0WbapA4vBCDEFasx0q6G&team_id=T1DC2JH3J&team_domain=testteamnow&channel_id=G8PSS9T3V&channel_name=foobar&user_id=U2CERLKJA&user_name=roadrunner&command=%2Fwebhook-collect&text=&response_url=https%3A%2F%2Fhooks.slack.com%2Fcommands%2FT1DC2JH3J%2F397700885554%2F96rGlfmibIGlgcZRskXaIFfN&trigger_id=398738663015.47445629121.803a0bc887a14d10d2c447fce8b6703c";
        let now = DateTime::from_timestamp(1_531_420_618, 0).unwrap();
        assert_eq!(
            verify_signature(
                SECRET,
                "1531420618",
                body,
                "v0=a2114d57b48eac39b9ad189dd8316235a7b4a8d21a10bd27519666489c69b503",
                now,
            ),
            Ok(())
        );
    }

    #[test]
    fn a_signed_body_verifies_and_a_changed_one_does_not() {
        let now = Utc::now();
        let timestamp = now.timestamp().to_string();
        let signature = sign(SECRET, &timestamp, b"payload=x");
        assert_eq!(
            verify_signature(SECRET, &timestamp, b"payload=x", &signature, now),
            Ok(())
        );
        assert_eq!(
            verify_signature(SECRET, &timestamp, b"payload=y", &signature, now),
            Err(SignatureError::Mismatch)
        );
        assert_eq!(
            verify_signature(b"other", &timestamp, b"payload=x", &signature, now),
            Err(SignatureError::Mismatch)
        );
    }

    #[test]
    fn a_malformed_signature_or_timestamp_is_refused() {
        let now = Utc::now();
        let timestamp = now.timestamp().to_string();
        for signature in ["", "v0=", "v1=00", "v0=zz", "v0=abc", "a2114d57"] {
            assert_eq!(
                verify_signature(SECRET, &timestamp, b"x", signature, now),
                Err(SignatureError::Malformed),
                "{signature}"
            );
        }
        let signature = sign(SECRET, "soon", b"x");
        assert_eq!(
            verify_signature(SECRET, "soon", b"x", &signature, now),
            Err(SignatureError::Malformed)
        );
    }

    #[test]
    fn a_request_older_than_five_minutes_is_stale() {
        let now = Utc::now();
        for at in [now - Duration::seconds(301), now + Duration::seconds(301)] {
            let timestamp = at.timestamp().to_string();
            let signature = sign(SECRET, &timestamp, b"x");
            assert_eq!(
                verify_signature(SECRET, &timestamp, b"x", &signature, now),
                Err(SignatureError::Stale)
            );
        }
        let recent = (now - Duration::seconds(299)).timestamp().to_string();
        let signature = sign(SECRET, &recent, b"x");
        assert_eq!(
            verify_signature(SECRET, &recent, b"x", &signature, now),
            Ok(())
        );
    }

    #[test]
    fn an_approve_or_refuse_click_is_parsed() {
        let id = Uuid::now_v7();
        let SlackInteraction::Decide(approve) =
            parse_interaction(&form(&click("approve", &id.to_string()))).unwrap()
        else {
            panic!("not a decision");
        };
        assert_eq!(approve.user_id, "U0123ABCD");
        assert_eq!(approve.approval_id, ApprovalId(id));
        assert_eq!(approve.verdict, Verdict::Approve);
        assert_eq!(
            approve.response_url,
            "https://hooks.slack.com/actions/T1/1/abc"
        );
        let SlackInteraction::Decide(refuse) =
            parse_interaction(&form(&click("refuse", &id.to_string()))).unwrap()
        else {
            panic!("not a decision");
        };
        assert_eq!(refuse.verdict, Verdict::Reject);
    }

    #[test]
    fn other_interactions_are_ignored() {
        assert_eq!(
            parse_interaction(&form(&click("open", ""))).unwrap(),
            SlackInteraction::Ignored
        );
        assert_eq!(
            parse_interaction(&form(
                &json!({"type": "view_submission", "user": {"id": "U0123ABCD"}})
            ))
            .unwrap(),
            SlackInteraction::Ignored
        );
        assert_eq!(
            parse_interaction(&form(&json!({"type": "block_actions", "actions": []}))).unwrap(),
            SlackInteraction::Ignored
        );
    }

    #[test]
    fn a_decision_reads_as_who_decided_or_why_not() {
        let approved = SlackOutcome::from_decision(Ok(Verdict::Approve), "Claire");
        assert_eq!(approved.text(), "Approuvé par Claire");
        assert!(approved.replaces_message());
        let refused = SlackOutcome::from_decision(Ok(Verdict::Reject), "Claire");
        assert_eq!(refused.text(), "Refusé par Claire");
        let forbidden = CoreError::Forbidden { reason: None };
        let needs_console = SlackOutcome::from_decision(Err(&forbidden), "Claire");
        assert_eq!(needs_console, SlackOutcome::NeedsConsole);
        assert!(needs_console.text().contains("console"));
        assert!(!needs_console.replaces_message());
        let conflict = CoreError::Conflict("decided".into());
        assert_eq!(
            SlackOutcome::from_decision(Err(&conflict), "Claire"),
            SlackOutcome::AlreadyDecided
        );
        assert_eq!(
            SlackOutcome::from_decision(Err(&CoreError::NotFound), "Claire"),
            SlackOutcome::UnknownApproval
        );
        let database = CoreError::Database("down".into());
        assert_eq!(
            SlackOutcome::from_decision(Err(&database), "Claire"),
            SlackOutcome::Failed
        );
        assert!(SlackOutcome::Unlinked.text().contains("ompte non relié"));
        assert!(!SlackOutcome::Unlinked.replaces_message());
    }

    #[test]
    fn a_broken_interaction_is_invalid() {
        let id = Uuid::now_v7().to_string();
        let mut no_user = click("approve", &id);
        no_user["user"]["id"] = json!("<!channel>");
        let mut no_url = click("approve", &id);
        no_url["response_url"] = json!(null);
        for body in [
            b"nothing=here".to_vec(),
            b"payload=%7Bnot-json".to_vec(),
            form(&click("approve", "not-a-uuid")),
            form(&no_user),
            form(&no_url),
        ] {
            assert!(matches!(
                parse_interaction(&body),
                Err(CoreError::Invalid(_))
            ));
        }
    }
}
