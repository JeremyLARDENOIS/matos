pub mod email;
pub mod postgres;
pub mod slack;

use matos_common::CoreError;

pub use email::SmtpMailer;
pub use postgres::{PgDeliveryRepository, PgNotificationFeed, PgNotificationSettingsRepository};
pub use slack::{SlackBot, SlackInteractivity, SlackReply};

use crate::domain::notification::{Channel, Delivery, EnabledChannels, ports::NotificationSender};

/// The channels the worker sends through; one left `None` is disabled.
#[derive(Clone)]
pub struct NotificationChannels {
    console_url: String,
    email: Option<SmtpMailer>,
    slack: Option<SlackBot>,
}

impl NotificationChannels {
    pub fn new(console_url: &str, email: Option<SmtpMailer>, slack: Option<SlackBot>) -> Self {
        Self {
            console_url: console_url.to_owned(),
            email,
            slack,
        }
    }
}

fn disabled(channel: Channel) -> CoreError {
    CoreError::Internal(format!("the {} channel is disabled", channel.as_str()))
}

impl NotificationSender for NotificationChannels {
    fn channels(&self) -> EnabledChannels {
        EnabledChannels {
            email: self.email.is_some(),
            slack: self.slack.is_some(),
        }
    }

    async fn send(&self, delivery: &Delivery) -> Result<(), CoreError> {
        match delivery.channel {
            Channel::Email => match &self.email {
                Some(mailer) => {
                    mailer
                        .send(&delivery.recipient, &delivery.message, &self.console_url)
                        .await
                }
                None => Err(disabled(Channel::Email)),
            },
            Channel::Slack => match &self.slack {
                Some(bot) => {
                    bot.post(&delivery.recipient, &delivery.message, &self.console_url)
                        .await
                }
                None => Err(disabled(Channel::Slack)),
            },
        }
    }
}
