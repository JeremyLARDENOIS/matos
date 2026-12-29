pub mod planner;
pub mod ports;
pub mod service;
pub mod slack;

use chrono::{DateTime, Duration, Utc};
use matos_common::{CoreError, OrganizationId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

pub const NOTIFICATION_PROJECTION: &str = "notifications";
pub const SUMMARY_MAX_CHARS: usize = 500;
pub const TITLE_MAX_CHARS: usize = 300;
pub const EMAIL_MAX_CHARS: usize = 254;
pub const ERROR_MAX_CHARS: usize = 1_000;
pub const MAX_ATTEMPTS: i16 = 3;

/// What waits for a member.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitKind {
    Approval,
    Question,
    FailedRun,
}

impl WaitKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approval => "approval",
            Self::Question => "question",
            Self::FailedRun => "failed_run",
        }
    }

    /// The sentence a notification opens with.
    pub fn sentence(self) -> &'static str {
        match self {
            Self::Approval => "Une validation attend votre décision",
            Self::Question => "Un agent attend votre réponse",
            Self::FailedRun => "Une exécution a échoué",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Email,
    Slack,
}

impl Channel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Slack => "slack",
        }
    }
}

impl TryFrom<&str> for Channel {
    type Error = CoreError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "email" => Ok(Self::Email),
            "slack" => Ok(Self::Slack),
            other => Err(CoreError::Invalid(format!(
                "unknown notification channel {other}"
            ))),
        }
    }
}

/// The channels this deployment can send through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EnabledChannels {
    pub email: bool,
    pub slack: bool,
}

impl EnabledChannels {
    pub fn any(self) -> bool {
        self.email || self.slack
    }
}

/// How one member wants to hear what waits for them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationSettings {
    pub organization_id: OrganizationId,
    pub member_subject: String,
    pub email: Option<String>,
    pub email_enabled: bool,
    pub slack_user_id: Option<String>,
    pub slack_enabled: bool,
    pub notify_approvals: bool,
    pub notify_questions: bool,
    pub notify_failed_runs: bool,
    /// Off by default: only the title and a link leave Matos.
    pub include_content: bool,
    /// `None` until the member saves them.
    pub updated_at: Option<DateTime<Utc>>,
}

impl NotificationSettings {
    pub fn defaults(organization_id: OrganizationId, member_subject: &str) -> Self {
        Self {
            organization_id,
            member_subject: member_subject.to_owned(),
            email: None,
            email_enabled: false,
            slack_user_id: None,
            slack_enabled: false,
            notify_approvals: true,
            notify_questions: true,
            notify_failed_runs: true,
            include_content: false,
            updated_at: None,
        }
    }

    pub fn wants(&self, kind: WaitKind) -> bool {
        match kind {
            WaitKind::Approval => self.notify_approvals,
            WaitKind::Question => self.notify_questions,
            WaitKind::FailedRun => self.notify_failed_runs,
        }
    }

    /// Where to send: each channel both the member and the deployment enabled.
    pub fn recipients(&self, channels: EnabledChannels) -> Vec<(Channel, &str)> {
        let email = self
            .email
            .as_deref()
            .filter(|_| channels.email && self.email_enabled)
            .map(|address| (Channel::Email, address));
        let slack = self
            .slack_user_id
            .as_deref()
            .filter(|_| channels.slack && self.slack_enabled)
            .map(|user| (Channel::Slack, user));
        email.into_iter().chain(slack).collect()
    }
}

/// The settings a member submits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsUpdate {
    pub email: Option<String>,
    pub email_enabled: bool,
    pub slack_user_id: Option<String>,
    pub slack_enabled: bool,
    pub notify_approvals: bool,
    pub notify_questions: bool,
    pub notify_failed_runs: bool,
    pub include_content: bool,
}

fn filled(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

impl SettingsUpdate {
    pub fn apply(
        self,
        organization_id: OrganizationId,
        member_subject: &str,
        now: DateTime<Utc>,
    ) -> Result<NotificationSettings, CoreError> {
        let email = filled(self.email);
        if let Some(address) = email.as_deref()
            && !valid_email(address)
        {
            return Err(CoreError::Invalid("the email address is not valid".into()));
        }
        let slack_user_id = filled(self.slack_user_id);
        if let Some(user) = slack_user_id.as_deref()
            && !valid_slack_user_id(user)
        {
            return Err(CoreError::Invalid(
                "the Slack user id must look like U0123ABCD".into(),
            ));
        }
        if self.email_enabled && email.is_none() {
            return Err(CoreError::Invalid(
                "give an email address to enable email".into(),
            ));
        }
        if self.slack_enabled && slack_user_id.is_none() {
            return Err(CoreError::Invalid(
                "give a Slack user id to enable Slack".into(),
            ));
        }
        Ok(NotificationSettings {
            organization_id,
            member_subject: member_subject.to_owned(),
            email,
            email_enabled: self.email_enabled,
            slack_user_id,
            slack_enabled: self.slack_enabled,
            notify_approvals: self.notify_approvals,
            notify_questions: self.notify_questions,
            notify_failed_runs: self.notify_failed_runs,
            include_content: self.include_content,
            updated_at: Some(now),
        })
    }
}

pub fn valid_email(address: &str) -> bool {
    if address.chars().count() > EMAIL_MAX_CHARS
        || address
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "<>()[],;:\\\"".contains(c))
    {
        return false;
    }
    let Some((local, domain)) = address.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && local.len() <= 64
        && !domain.contains('@')
        && domain.contains('.')
        && domain
            .split('.')
            .all(|label| !label.is_empty() && !label.starts_with('-') && !label.ends_with('-'))
}

/// `^[UW][A-Z0-9]{8,11}$`.
pub fn valid_slack_user_id(user: &str) -> bool {
    let mut chars = user.chars();
    matches!(chars.next(), Some('U' | 'W'))
        && (9..=12).contains(&user.len())
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
}

pub fn clipped(value: &str, max: usize) -> String {
    let value = value.trim();
    if value.chars().count() <= max {
        return value.to_owned();
    }
    let mut cut: String = value.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

/// What an event leaves waiting for one member, before their privacy choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wait {
    pub member_subject: String,
    pub kind: WaitKind,
    pub title: String,
    /// A console path.
    pub link: String,
    /// The approval or question itself; it leaves Matos only on request.
    pub content: Option<String>,
    pub approval_id: Option<Uuid>,
}

/// What leaves Matos for one member.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub kind: WaitKind,
    pub title: String,
    /// A console path.
    pub link: String,
    pub summary: Option<String>,
    pub approval_id: Option<Uuid>,
}

impl Wait {
    pub fn message(&self, include_content: bool) -> Message {
        let title = clipped(&self.title, TITLE_MAX_CHARS);
        Message {
            kind: self.kind,
            title: if title.is_empty() {
                "Matos".into()
            } else {
                title
            },
            link: self.link.clone(),
            summary: self
                .content
                .as_deref()
                .filter(|_| include_content)
                .map(|content| clipped(content, SUMMARY_MAX_CHARS))
                .filter(|summary| !summary.is_empty()),
            approval_id: self.approval_id,
        }
    }
}

/// One message to one member on one channel.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delivery {
    pub id: Uuid,
    pub organization_id: OrganizationId,
    pub event_id: Uuid,
    pub member_subject: String,
    pub channel: Channel,
    /// The email address or the Slack user id.
    pub recipient: String,
    pub message: Message,
    pub attempts: i16,
    pub created_at: DateTime<Utc>,
}

/// The deliveries a wait gives a member, following their settings.
pub fn deliveries(
    event_id: Uuid,
    wait: &Wait,
    settings: &NotificationSettings,
    channels: EnabledChannels,
    now: DateTime<Utc>,
) -> Vec<Delivery> {
    if !settings.wants(wait.kind) || settings.member_subject != wait.member_subject {
        return Vec::new();
    }
    let message = wait.message(settings.include_content);
    settings
        .recipients(channels)
        .into_iter()
        .map(|(channel, recipient)| Delivery {
            id: Uuid::now_v7(),
            organization_id: settings.organization_id,
            event_id,
            member_subject: settings.member_subject.clone(),
            channel,
            recipient: recipient.to_owned(),
            message: message.clone(),
            attempts: 0,
            created_at: now,
        })
        .collect()
}

/// How long to wait before the next attempt, once `attempt` is made.
pub fn retry_delay(attempt: i16) -> Duration {
    let exponent = u32::try_from(attempt.clamp(1, MAX_ATTEMPTS) - 1).unwrap_or_default();
    Duration::seconds(30 * 4_i64.pow(exponent))
}

/// The console path of a card.
pub fn card_link(card_id: Uuid) -> String {
    format!("/tasks/{card_id}")
}

/// What an approval asks, for a member who wants the content.
pub fn approval_summary(title: &str, detail: &Value) -> String {
    let extra = if let Some(plan) = detail["plan"].as_str() {
        plan.to_owned()
    } else if let Some(tool) = detail["tool"].as_str() {
        let arguments = detail
            .get("arguments")
            .or_else(|| detail.get("arguments_preview"))
            .map(Value::to_string)
            .unwrap_or_default();
        format!("{tool} {arguments}")
    } else if let Some(issues) = detail["issues"].as_array() {
        issues
            .iter()
            .filter_map(|issue| issue["title"].as_str())
            .map(|title| format!("- {title}"))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        String::new()
    };
    let summary = if extra.trim().is_empty() {
        title.to_owned()
    } else {
        format!("{title}\n{}", extra.trim())
    };
    clipped(&summary, SUMMARY_MAX_CHARS)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn settings() -> NotificationSettings {
        NotificationSettings {
            email: Some("claire@acme.test".into()),
            email_enabled: true,
            slack_user_id: Some("U0123ABCD".into()),
            slack_enabled: true,
            ..NotificationSettings::defaults(OrganizationId::new(), "user-1")
        }
    }

    fn wait(kind: WaitKind) -> Wait {
        Wait {
            member_subject: "user-1".into(),
            kind,
            title: "Facture".into(),
            link: "/tasks/1".into(),
            content: Some("Le contenu secret".into()),
            approval_id: None,
        }
    }

    const BOTH: EnabledChannels = EnabledChannels {
        email: true,
        slack: true,
    };

    fn update() -> SettingsUpdate {
        SettingsUpdate {
            email: Some(" claire@acme.test ".into()),
            email_enabled: true,
            slack_user_id: Some("W0123ABCDE".into()),
            slack_enabled: false,
            notify_approvals: true,
            notify_questions: false,
            notify_failed_runs: true,
            include_content: false,
        }
    }

    #[test]
    fn the_defaults_notify_everything_without_content_nor_channel() {
        let defaults = NotificationSettings::defaults(OrganizationId::new(), "user-1");
        assert!(defaults.notify_approvals && defaults.notify_questions);
        assert!(defaults.notify_failed_runs);
        assert!(!defaults.include_content);
        assert!(defaults.recipients(BOTH).is_empty());
    }

    #[test]
    fn a_channel_needs_the_member_and_the_deployment() {
        let mut settings = settings();
        assert_eq!(
            settings.recipients(BOTH),
            [
                (Channel::Email, "claire@acme.test"),
                (Channel::Slack, "U0123ABCD")
            ]
        );
        assert_eq!(
            settings.recipients(EnabledChannels {
                email: false,
                slack: true
            }),
            [(Channel::Slack, "U0123ABCD")]
        );
        settings.slack_enabled = false;
        assert_eq!(
            settings.recipients(BOTH),
            [(Channel::Email, "claire@acme.test")]
        );
    }

    #[test]
    fn each_kind_follows_its_own_toggle() {
        let mut settings = settings();
        settings.notify_questions = false;
        assert!(
            deliveries(
                Uuid::now_v7(),
                &wait(WaitKind::Question),
                &settings,
                BOTH,
                Utc::now()
            )
            .is_empty()
        );
        assert_eq!(
            deliveries(
                Uuid::now_v7(),
                &wait(WaitKind::Approval),
                &settings,
                BOTH,
                Utc::now()
            )
            .len(),
            2
        );
        settings.notify_approvals = false;
        assert!(
            deliveries(
                Uuid::now_v7(),
                &wait(WaitKind::Approval),
                &settings,
                BOTH,
                Utc::now()
            )
            .is_empty()
        );
        settings.notify_failed_runs = false;
        assert!(
            deliveries(
                Uuid::now_v7(),
                &wait(WaitKind::FailedRun),
                &settings,
                BOTH,
                Utc::now()
            )
            .is_empty()
        );
    }

    #[test]
    fn a_wait_for_someone_else_gives_nothing() {
        let mut other = wait(WaitKind::Approval);
        other.member_subject = "user-2".into();
        assert!(deliveries(Uuid::now_v7(), &other, &settings(), BOTH, Utc::now()).is_empty());
    }

    #[test]
    fn the_content_leaves_only_when_the_member_asked() {
        let wait = wait(WaitKind::Question);
        let private = wait.message(false);
        assert_eq!(private.title, "Facture");
        assert_eq!(private.link, "/tasks/1");
        assert_eq!(private.summary, None);
        let mut settings = settings();
        let delivered = deliveries(Uuid::now_v7(), &wait, &settings, BOTH, Utc::now());
        assert!(
            delivered
                .iter()
                .all(|delivery| delivery.message.summary.is_none())
        );
        settings.include_content = true;
        let delivered = deliveries(Uuid::now_v7(), &wait, &settings, BOTH, Utc::now());
        assert!(
            delivered
                .iter()
                .all(|delivery| delivery.message.summary.as_deref() == Some("Le contenu secret"))
        );
    }

    #[test]
    fn the_summary_is_bounded_to_500_characters() {
        let mut long = wait(WaitKind::Question);
        long.content = Some("é".repeat(SUMMARY_MAX_CHARS * 2));
        let summary = long.message(true).summary.unwrap();
        assert_eq!(summary.chars().count(), SUMMARY_MAX_CHARS);
        assert!(summary.ends_with('…'));
    }

    #[test]
    fn an_update_is_trimmed_and_validated() {
        let saved = update()
            .apply(OrganizationId::new(), "user-1", Utc::now())
            .unwrap();
        assert_eq!(saved.email.as_deref(), Some("claire@acme.test"));
        assert_eq!(saved.slack_user_id.as_deref(), Some("W0123ABCDE"));
        assert!(!saved.notify_questions);
        assert!(saved.updated_at.is_some());

        let cleared = SettingsUpdate {
            email: Some("  ".into()),
            email_enabled: false,
            slack_user_id: None,
            ..update()
        }
        .apply(OrganizationId::new(), "user-1", Utc::now())
        .unwrap();
        assert_eq!(cleared.email, None);
        assert_eq!(cleared.slack_user_id, None);

        for refused in [
            SettingsUpdate {
                email: Some("not-an-email".into()),
                ..update()
            },
            SettingsUpdate {
                slack_user_id: Some("u0123abcd".into()),
                ..update()
            },
            SettingsUpdate {
                email: None,
                ..update()
            },
            SettingsUpdate {
                slack_user_id: None,
                slack_enabled: true,
                ..update()
            },
        ] {
            assert!(matches!(
                refused.apply(OrganizationId::new(), "user-1", Utc::now()),
                Err(CoreError::Invalid(_))
            ));
        }
    }

    #[test]
    fn email_shapes() {
        for good in ["a@b.co", "claire.martin+matos@acme.example.org"] {
            assert!(valid_email(good), "{good}");
        }
        for bad in [
            "",
            "a",
            "a@b",
            "@b.co",
            "a@@b.co",
            "a b@c.co",
            "a@b..co",
            "a@-b.co",
            "a@b.co\r\nBcc: x@y.z",
            "<a@b.co>",
            "a,b@c.co",
        ] {
            assert!(!valid_email(bad), "{bad}");
        }
        assert!(!valid_email(&format!("{}@b.co", "a".repeat(65))));
        assert!(!valid_email(&format!("a@{}.co", "b".repeat(260))));
    }

    #[test]
    fn slack_user_id_shapes() {
        for good in ["U01234567", "W0123ABCD", "U0123456789A"] {
            assert!(valid_slack_user_id(good), "{good}");
        }
        for bad in [
            "",
            "U1234567",
            "U0123456789AB",
            "C0123ABCD",
            "u0123ABCD",
            "U0123abcd",
            "U0123-ABCD",
            "U0123ÀBCD",
        ] {
            assert!(!valid_slack_user_id(bad), "{bad}");
        }
    }

    #[test]
    fn retries_back_off() {
        assert_eq!(retry_delay(1), Duration::seconds(30));
        assert_eq!(retry_delay(2), Duration::minutes(2));
        assert_eq!(retry_delay(3), Duration::minutes(8));
        assert_eq!(retry_delay(9), Duration::minutes(8));
    }

    #[test]
    fn an_approval_summary_says_what_is_asked() {
        assert_eq!(
            approval_summary("Plan", &json!({"plan": "1. changer x"})),
            "Plan\n1. changer x"
        );
        assert_eq!(
            approval_summary(
                "Écriture",
                &json!({"tool": "create_issue", "arguments": {"a": 1}})
            ),
            "Écriture\ncreate_issue {\"a\":1}"
        );
        assert_eq!(
            approval_summary(
                "Issues",
                &json!({"issues": [{"title": "Un"}, {"title": "Deux"}]})
            ),
            "Issues\n- Un\n- Deux"
        );
        assert_eq!(approval_summary("Seul", &json!({})), "Seul");
        assert_eq!(
            approval_summary("t", &json!({"plan": "x".repeat(2_000)}))
                .chars()
                .count(),
            SUMMARY_MAX_CHARS
        );
    }

    #[test]
    fn a_message_round_trips_through_json() {
        let message = Message {
            kind: WaitKind::FailedRun,
            title: "t".into(),
            link: "/inbox".into(),
            summary: None,
            approval_id: Some(Uuid::now_v7()),
        };
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(value["kind"], "failed_run");
        assert_eq!(serde_json::from_value::<Message>(value).unwrap(), message);
    }
}
