use chrono::{DateTime, Utc};
use matos_common::CoreError;
use matos_macros::transactional;
use uuid::Uuid;

use super::MatosUseCase;
use crate::domain::{
    authorization::Subject,
    execution::ports::CodeHost,
    notification::{
        Delivery, EnabledChannels, NotificationSettings, SettingsUpdate,
        planner::NotificationPlanner,
        ports::NotificationSender,
        service::{DeliveryService, NotificationSettingsService, SlackClicker},
        slack::{SlackDecision, SlackOutcome},
    },
};

impl MatosUseCase {
    #[transactional(notification_settings)]
    pub async fn notification_settings(
        &self,
        subject: Subject,
    ) -> Result<NotificationSettings, CoreError> {
        NotificationSettingsService::new(notification_settings_repository)
            .get(&subject)
            .await
    }

    #[transactional(notification_settings)]
    pub async fn update_notification_settings(
        &self,
        subject: Subject,
        update: SettingsUpdate,
    ) -> Result<NotificationSettings, CoreError> {
        NotificationSettingsService::new(notification_settings_repository)
            .update(&subject, update, Utc::now())
            .await
    }

    /// Plans the deliveries of one batch of outbox events; returns how many
    /// events it read. Several workers may call it: the cursor is locked.
    #[transactional(notification_feed)]
    pub async fn plan_notifications(
        &self,
        channels: EnabledChannels,
        batch: i64,
        settle_secs: i64,
    ) -> Result<usize, CoreError> {
        NotificationPlanner::new(notification_feed_repository, channels)
            .plan(batch, settle_secs, Utc::now())
            .await
    }

    /// Sends the deliveries due, each outside any transaction; a failure is
    /// logged and retried later, never returned. Returns how many it tried.
    pub async fn deliver_notifications<S: NotificationSender>(
        &self,
        sender: &S,
        batch: i64,
    ) -> Result<usize, CoreError> {
        let claimed = self.claim_notifications(Utc::now(), batch).await?;
        for delivery in &claimed {
            let sent = sender.send(delivery).await;
            if let Err(error) = &sent {
                tracing::warn!(
                    delivery_id = %delivery.id,
                    channel = delivery.channel.as_str(),
                    attempt = delivery.attempts,
                    %error,
                    "a notification was not delivered"
                );
            }
            if let Err(error) = self
                .record_notification(delivery, sent.as_ref().map(|_| ()), Utc::now())
                .await
            {
                tracing::warn!(delivery_id = %delivery.id, %error, "a notification outcome was not recorded");
            }
        }
        Ok(claimed.len())
    }

    #[transactional(notification_delivery)]
    async fn claim_notifications(
        &self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<Delivery>, CoreError> {
        DeliveryService::new(notification_delivery_repository)
            .claim(now, limit)
            .await
    }

    #[transactional(notification_delivery)]
    async fn record_notification(
        &self,
        delivery: &Delivery,
        outcome: Result<(), &CoreError>,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        DeliveryService::new(notification_delivery_repository)
            .record(delivery, outcome, now)
            .await
    }

    #[transactional(notification_settings)]
    async fn slack_clicker(
        &self,
        slack_user_id: &str,
        approval_id: Uuid,
    ) -> Result<SlackClicker, CoreError> {
        NotificationSettingsService::new(notification_settings_repository)
            .slack_clicker(slack_user_id, approval_id)
            .await
    }

    /// Decides an approval for the member a Slack user is linked to, through
    /// the same use case and policy as the console. Roles are not known
    /// outside a FerrisKey token, so the member decides as a non-admin.
    pub async fn decide_approval_from_slack<H: CodeHost>(
        &self,
        host: &H,
        decision: &SlackDecision,
    ) -> Result<SlackOutcome, CoreError> {
        let member = match self
            .slack_clicker(&decision.user_id, decision.approval_id.0)
            .await?
        {
            SlackClicker::Unlinked => return Ok(SlackOutcome::Unlinked),
            SlackClicker::UnknownApproval => return Ok(SlackOutcome::UnknownApproval),
            SlackClicker::Member(member) => member,
        };
        let subject = Subject {
            id: member.member_subject,
            organization_id: member.organization_id,
            actor: None,
            is_admin: false,
        };
        let decided = self
            .decide_approval(host, subject, decision.approval_id, decision.verdict, None)
            .await;
        if let Err(error) = &decided {
            tracing::info!(approval_id = %decision.approval_id.0, %error, "a Slack decision was not recorded");
        }
        Ok(SlackOutcome::from_decision(
            decided.as_ref().map(|_| decision.verdict),
            &member.name,
        ))
    }
}
