use lettre::{
    AsyncSmtpTransport, AsyncTransport, Tokio1Executor,
    message::{Mailbox, header::ContentType},
};
use matos_common::CoreError;

use super::slack::absolute_link;
use crate::domain::notification::Message;

fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

pub fn email_subject(message: &Message) -> String {
    one_line(&format!(
        "[Matos] {} : {}",
        message.kind.sentence(),
        message.title
    ))
}

/// Plain text: the kind of wait, the title, the summary when the member
/// asked for it, and the link to the console.
pub fn email_body(message: &Message, console_url: &str) -> String {
    let mut body = format!(
        "{}.\n\n{}\n",
        message.kind.sentence(),
        one_line(&message.title)
    );
    if let Some(summary) = &message.summary {
        body.push('\n');
        body.push_str(summary);
        body.push('\n');
    }
    body.push_str(&format!(
        "\nOuvrir dans Matos : {}\n",
        absolute_link(console_url, &message.link)
    ));
    body
}

/// Sends plain text emails through an SMTP relay.
#[derive(Clone)]
pub struct SmtpMailer {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
}

impl SmtpMailer {
    /// `url` is `smtps://user:pass@host:port` (or `smtp://` with STARTTLS
    /// through `?tls=required`).
    pub fn new(url: &str, from: &str) -> Result<Self, CoreError> {
        let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
            .map_err(|_| CoreError::Invalid("NOTIFY_SMTP_URL is not a valid SMTP url".into()))?
            .build();
        let from = from
            .parse::<Mailbox>()
            .map_err(|error| CoreError::Invalid(format!("NOTIFY_EMAIL_FROM: {error}")))?;
        Ok(Self { transport, from })
    }

    pub fn compose(
        &self,
        to: &str,
        message: &Message,
        console_url: &str,
    ) -> Result<lettre::Message, CoreError> {
        let to = to
            .parse::<Mailbox>()
            .map_err(|error| CoreError::Invalid(format!("recipient address: {error}")))?;
        lettre::Message::builder()
            .from(self.from.clone())
            .to(to)
            .subject(email_subject(message))
            .header(ContentType::TEXT_PLAIN)
            .body(email_body(message, console_url))
            .map_err(|error| CoreError::Internal(format!("building the email: {error}")))
    }

    pub async fn send(
        &self,
        to: &str,
        message: &Message,
        console_url: &str,
    ) -> Result<(), CoreError> {
        let email = self.compose(to, message, console_url)?;
        self.transport
            .send(email)
            .await
            .map(|_| ())
            .map_err(|error| CoreError::Internal(format!("smtp: {error}")))
    }
}

#[cfg(test)]
mod tests {
    use crate::domain::notification::WaitKind;

    use super::*;

    fn message(summary: Option<&str>) -> Message {
        Message {
            kind: WaitKind::Approval,
            title: "Facture\r\nBcc: evil@x.test".into(),
            link: "/approvals".into(),
            summary: summary.map(str::to_owned),
            approval_id: None,
        }
    }

    #[test]
    fn the_subject_stays_on_one_line() {
        let subject = email_subject(&message(None));
        assert_eq!(
            subject,
            "[Matos] Une validation attend votre décision : Facture  Bcc: evil@x.test"
        );
        assert!(!subject.contains('\n'));
    }

    #[test]
    fn the_body_has_the_kind_the_title_and_the_link_only() {
        let body = email_body(&message(None), "https://matos.test/");
        assert!(body.starts_with("Une validation attend votre décision.\n\nFacture"));
        assert!(body.ends_with("Ouvrir dans Matos : https://matos.test/approvals\n"));
        let shared = email_body(&message(Some("Le plan")), "https://matos.test");
        assert!(shared.contains("\nLe plan\n"));
        assert!(!body.contains("Le plan"));
    }

    #[test]
    fn a_composed_email_is_plain_text_from_the_configured_sender() {
        let mailer = SmtpMailer::new(
            "smtps://user:pass@smtp.example.test:465",
            "Matos <matos@example.test>",
        )
        .unwrap();
        let email = mailer
            .compose("claire@acme.test", &message(None), "https://matos.test")
            .unwrap();
        let raw = String::from_utf8(email.formatted()).unwrap();
        assert!(raw.contains("From: Matos <matos@example.test>"));
        assert!(raw.contains("To: claire@acme.test"));
        assert!(raw.contains("Content-Type: text/plain"));
        let (headers, _) = raw.split_once("\r\n\r\n").unwrap();
        assert!(!headers.contains("\r\nBcc:"));
        assert!(!raw.contains("\nBcc:"));
    }

    #[test]
    fn a_bad_configuration_is_refused() {
        assert!(SmtpMailer::new("not a url", "matos@example.test").is_err());
        assert!(SmtpMailer::new("smtps://smtp.example.test", "not an address").is_err());
    }
}
