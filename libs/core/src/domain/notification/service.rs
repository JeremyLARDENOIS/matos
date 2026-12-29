use chrono::{DateTime, Utc};
use matos_common::CoreError;
use uuid::Uuid;

use super::{
    Delivery, ERROR_MAX_CHARS, MAX_ATTEMPTS, NotificationSettings, SettingsUpdate, clipped,
    ports::{DeliveryRepository, LinkedMember, NotificationSettingsRepository},
};
use crate::domain::authorization::Subject;

fn member_only(subject: &Subject) -> Result<(), CoreError> {
    match subject.actor {
        Some(_) => Err(CoreError::Forbidden {
            reason: Some("an agent has no notification settings".into()),
        }),
        None => Ok(()),
    }
}

/// Who clicked in Slack, as far as Matos knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlackClicker {
    /// No member enabled Slack with this user id.
    Unlinked,
    /// Linked, but not in the organization of the approval, or no such approval.
    UnknownApproval,
    Member(LinkedMember),
}

pub struct NotificationSettingsService<R> {
    settings: R,
}

impl<R: NotificationSettingsRepository> NotificationSettingsService<R> {
    pub fn new(settings: R) -> Self {
        Self { settings }
    }

    /// The caller's own settings, or the defaults.
    pub async fn get(mut self, subject: &Subject) -> Result<NotificationSettings, CoreError> {
        member_only(subject)?;
        Ok(self
            .settings
            .find(subject.organization_id, &subject.id)
            .await?
            .unwrap_or_else(|| {
                NotificationSettings::defaults(subject.organization_id, &subject.id)
            }))
    }

    pub async fn update(
        mut self,
        subject: &Subject,
        update: SettingsUpdate,
        now: DateTime<Utc>,
    ) -> Result<NotificationSettings, CoreError> {
        member_only(subject)?;
        let settings = update.apply(subject.organization_id, &subject.id, now)?;
        self.settings.save(&settings).await?;
        Ok(settings)
    }

    /// The member a Slack user acts as on an approval: the one linked in the
    /// approval's organization.
    pub async fn slack_clicker(
        mut self,
        slack_user_id: &str,
        approval_id: Uuid,
    ) -> Result<SlackClicker, CoreError> {
        let linked = self.settings.slack_members(slack_user_id).await?;
        if linked.is_empty() {
            return Ok(SlackClicker::Unlinked);
        }
        let Some(organization_id) = self.settings.approval_organization(approval_id).await? else {
            return Ok(SlackClicker::UnknownApproval);
        };
        Ok(linked
            .into_iter()
            .find(|member| member.organization_id == organization_id)
            .map_or(SlackClicker::UnknownApproval, SlackClicker::Member))
    }
}

pub struct DeliveryService<R> {
    deliveries: R,
}

impl<R: DeliveryRepository> DeliveryService<R> {
    pub fn new(deliveries: R) -> Self {
        Self { deliveries }
    }

    pub async fn claim(
        mut self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> Result<Vec<Delivery>, CoreError> {
        self.deliveries.claim_due(now, limit).await
    }

    /// Records how an attempt went; the third failure is the last.
    pub async fn record(
        mut self,
        delivery: &Delivery,
        outcome: Result<(), &CoreError>,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        match outcome {
            Ok(()) => self.deliveries.mark_sent(delivery.id, now).await,
            Err(error) => {
                let give_up = delivery.attempts >= MAX_ATTEMPTS;
                self.deliveries
                    .mark_failed(
                        delivery.id,
                        &clipped(&error.to_string(), ERROR_MAX_CHARS),
                        give_up,
                    )
                    .await
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use matos_common::OrganizationId;

    use super::*;
    use crate::domain::notification::{
        Channel, Message, WaitKind,
        ports::{MockDeliveryRepository, MockNotificationSettingsRepository},
    };

    fn subject(actor: Option<&str>) -> Subject {
        Subject {
            id: "user-1".into(),
            organization_id: OrganizationId::new(),
            actor: actor.map(str::to_owned),
            is_admin: false,
        }
    }

    fn update() -> SettingsUpdate {
        SettingsUpdate {
            email: None,
            email_enabled: false,
            slack_user_id: Some("U0123ABCD".into()),
            slack_enabled: true,
            notify_approvals: true,
            notify_questions: true,
            notify_failed_runs: false,
            include_content: false,
        }
    }

    #[tokio::test]
    async fn a_member_without_settings_reads_the_defaults() {
        let mut repository = MockNotificationSettingsRepository::new();
        repository
            .expect_find()
            .withf(|_, member| member == "user-1")
            .returning(|_, _| Box::pin(async { Ok(None) }));
        let caller = subject(None);
        let settings = NotificationSettingsService::new(repository)
            .get(&caller)
            .await
            .unwrap();
        assert_eq!(
            settings,
            NotificationSettings::defaults(caller.organization_id, "user-1")
        );
    }

    #[tokio::test]
    async fn a_member_saves_their_own_settings() {
        let mut repository = MockNotificationSettingsRepository::new();
        repository
            .expect_save()
            .times(1)
            .withf(|settings| settings.member_subject == "user-1" && settings.slack_enabled)
            .returning(|_| Box::pin(async { Ok(()) }));
        let saved = NotificationSettingsService::new(repository)
            .update(&subject(None), update(), Utc::now())
            .await
            .unwrap();
        assert!(!saved.notify_failed_runs);
    }

    #[tokio::test]
    async fn an_agent_has_no_settings() {
        let mut repository = MockNotificationSettingsRepository::new();
        repository.expect_find().never();
        repository.expect_save().never();
        let agent = subject(Some("matos-agent-writer"));
        assert!(matches!(
            NotificationSettingsService::new(repository)
                .get(&agent)
                .await,
            Err(CoreError::Forbidden { .. })
        ));
        let mut repository = MockNotificationSettingsRepository::new();
        repository.expect_save().never();
        assert!(matches!(
            NotificationSettingsService::new(repository)
                .update(&agent, update(), Utc::now())
                .await,
            Err(CoreError::Forbidden { .. })
        ));
    }

    #[tokio::test]
    async fn an_invalid_update_is_not_saved() {
        let mut repository = MockNotificationSettingsRepository::new();
        repository.expect_save().never();
        let refused = NotificationSettingsService::new(repository)
            .update(
                &subject(None),
                SettingsUpdate {
                    slack_user_id: Some("not-slack".into()),
                    ..update()
                },
                Utc::now(),
            )
            .await;
        assert!(matches!(refused, Err(CoreError::Invalid(_))));
    }

    fn linked(organization_id: OrganizationId, member: &str) -> LinkedMember {
        LinkedMember {
            organization_id,
            member_subject: member.into(),
            name: member.into(),
        }
    }

    #[tokio::test]
    async fn the_approval_organization_picks_among_linked_members() {
        let (first, second) = (OrganizationId::new(), OrganizationId::new());
        let clicker = |approval_org: Option<OrganizationId>, members: Vec<LinkedMember>| {
            let mut repository = MockNotificationSettingsRepository::new();
            repository.expect_slack_members().returning(move |_| {
                let members = members.clone();
                Box::pin(async move { Ok(members) })
            });
            repository
                .expect_approval_organization()
                .returning(move |_| Box::pin(async move { Ok(approval_org) }));
            NotificationSettingsService::new(repository).slack_clicker("U0123ABCD", Uuid::now_v7())
        };
        assert_eq!(
            clicker(Some(second), vec![linked(first, "a"), linked(second, "b")])
                .await
                .unwrap(),
            SlackClicker::Member(linked(second, "b"))
        );
        assert_eq!(
            clicker(Some(second), vec![]).await.unwrap(),
            SlackClicker::Unlinked
        );
        assert_eq!(
            clicker(Some(second), vec![linked(first, "a")])
                .await
                .unwrap(),
            SlackClicker::UnknownApproval
        );
        assert_eq!(
            clicker(None, vec![linked(first, "a")]).await.unwrap(),
            SlackClicker::UnknownApproval
        );
    }

    fn delivery(attempts: i16) -> Delivery {
        Delivery {
            id: Uuid::now_v7(),
            organization_id: OrganizationId::new(),
            event_id: Uuid::now_v7(),
            member_subject: "user-1".into(),
            channel: Channel::Slack,
            recipient: "U0123ABCD".into(),
            message: Message {
                kind: WaitKind::Approval,
                title: "t".into(),
                link: "/approvals".into(),
                summary: None,
                approval_id: None,
            },
            attempts,
            created_at: Utc::now(),
        }
    }

    #[tokio::test]
    async fn a_failure_is_retried_until_the_third_attempt() {
        for (attempts, gives_up) in [(1, false), (2, false), (3, true)] {
            let mut repository = MockDeliveryRepository::new();
            repository
                .expect_mark_failed()
                .times(1)
                .withf(move |_, error, give_up| error.contains("smtp down") && *give_up == gives_up)
                .returning(|_, _, _| Box::pin(async { Ok(()) }));
            let error = CoreError::Internal("smtp down".into());
            DeliveryService::new(repository)
                .record(&delivery(attempts), Err(&error), Utc::now())
                .await
                .unwrap();
        }
        let mut repository = MockDeliveryRepository::new();
        repository
            .expect_mark_sent()
            .times(1)
            .returning(|_, _| Box::pin(async { Ok(()) }));
        DeliveryService::new(repository)
            .record(&delivery(1), Ok(()), Utc::now())
            .await
            .unwrap();
    }
}
