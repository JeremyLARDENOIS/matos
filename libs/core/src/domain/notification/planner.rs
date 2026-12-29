//! Turns the outbox events that leave something waiting for a member into
//! deliveries. The planner reads the outbox in id order behind its own
//! cursor, like the inbox projection; the deliveries are sent afterwards,
//! outside the transaction. Replaying is harmless: a member gets at most one
//! delivery per event and channel.

use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId};
use matos_events::{
    DomainEvent, EventEnvelope, approval::ApprovalRequested, card::CardCommented, run::RunFinished,
};
use serde::de::DeserializeOwned;

use super::{
    EnabledChannels, NOTIFICATION_PROJECTION, Wait, WaitKind, approval_summary, card_link,
    deliveries,
    ports::{ApprovalFacts, CardFacts, NotificationFeed, RunFacts},
};
use crate::domain::agent_task::is_agent_actor;

const FAILED: &str = "failed";
const APPROVALS_LINK: &str = "/approvals";
const INBOX_LINK: &str = "/inbox";

/// Who decides an approval: the inbox's rule, the initiator of the run that
/// asked, else the creator of its card.
pub fn approval_recipient(run: Option<&RunFacts>, card: Option<&CardFacts>) -> Option<String> {
    run.map(|run| run.initiated_by.clone())
        .or_else(|| card.map(|card| card.created_by.clone()))
}

pub fn approval_wait(
    event: &ApprovalRequested,
    recipient: String,
    approval: Option<&ApprovalFacts>,
    card: Option<&CardFacts>,
) -> Wait {
    let title = card
        .map(|card| card.title.clone())
        .or_else(|| approval.map(|approval| approval.title.clone()))
        .unwrap_or_else(|| "Validation demandée".into());
    Wait {
        member_subject: recipient,
        kind: WaitKind::Approval,
        title,
        link: event
            .card_id
            .map_or_else(|| APPROVALS_LINK.to_owned(), card_link),
        content: approval.map(|approval| approval_summary(&approval.title, &approval.detail)),
        approval_id: Some(event.approval_id),
    }
}

/// An agent speaking on a card waits for the member who started its run, or
/// for the card's creator outside a run. A failed run says it itself.
pub fn question_wait(
    event: &CardCommented,
    card: &CardFacts,
    run: Option<&RunFacts>,
    body: Option<String>,
) -> Option<Wait> {
    event
        .author
        .actor
        .as_deref()
        .filter(|actor| is_agent_actor(actor))?;
    let recipient = match (event.run_id, run) {
        (Some(_), Some(run)) if run.status == FAILED => return None,
        (Some(_), Some(run)) => run.initiated_by.clone(),
        (Some(_), None) => return None,
        (None, _) => card.created_by.clone(),
    };
    Some(Wait {
        member_subject: recipient,
        kind: WaitKind::Question,
        title: card.title.clone(),
        link: card_link(event.card_id),
        content: body,
        approval_id: None,
    })
}

pub fn failed_run_wait(event: &RunFinished, run: &RunFacts) -> Option<Wait> {
    (event.status == FAILED).then(|| Wait {
        member_subject: run.initiated_by.clone(),
        kind: WaitKind::FailedRun,
        title: run.card_title.clone().unwrap_or_else(|| "Exécution".into()),
        link: run.card_id.map_or_else(|| INBOX_LINK.to_owned(), card_link),
        content: event.failure.clone(),
        approval_id: None,
    })
}

pub struct NotificationPlanner<F> {
    feed: F,
    channels: EnabledChannels,
}

fn open<Ev: DomainEvent + DeserializeOwned>(envelope: &EventEnvelope) -> Option<Ev> {
    match envelope.open::<Ev>()? {
        Ok(event) => Some(event),
        Err(error) => {
            tracing::warn!(event_id = %envelope.id, kind = %envelope.kind, %error, "an outbox event does not decode");
            None
        }
    }
}

impl<F: NotificationFeed> NotificationPlanner<F> {
    pub fn new(feed: F, channels: EnabledChannels) -> Self {
        Self { feed, channels }
    }

    /// Plans one batch; returns how many events it read.
    pub async fn plan(
        mut self,
        batch: i64,
        settle_secs: i64,
        now: DateTime<Utc>,
    ) -> Result<usize, CoreError> {
        let cursor = self.feed.lock_cursor(NOTIFICATION_PROJECTION).await?;
        let events = self.feed.events_after(cursor, settle_secs, batch).await?;
        let Some(last) = events.last().map(|event| event.id) else {
            return Ok(0);
        };
        if self.channels.any() {
            for envelope in &events {
                let organization_id = OrganizationId(envelope.organization_id);
                let Some(wait) = self.wait(envelope).await? else {
                    continue;
                };
                let Some(settings) = self
                    .feed
                    .settings(organization_id, &wait.member_subject)
                    .await?
                else {
                    continue;
                };
                for delivery in deliveries(envelope.id, &wait, &settings, self.channels, now) {
                    self.feed.insert_delivery(&delivery).await?;
                }
            }
        }
        self.feed.advance(NOTIFICATION_PROJECTION, last).await?;
        Ok(events.len())
    }

    async fn wait(&mut self, envelope: &EventEnvelope) -> Result<Option<Wait>, CoreError> {
        let organization_id = OrganizationId(envelope.organization_id);
        match envelope.kind.as_str() {
            ApprovalRequested::KIND => match open::<ApprovalRequested>(envelope) {
                Some(event) => self.approval(organization_id, &event).await,
                None => Ok(None),
            },
            CardCommented::KIND => match open::<CardCommented>(envelope) {
                Some(event) => self.question(organization_id, &event).await,
                None => Ok(None),
            },
            RunFinished::KIND => match open::<RunFinished>(envelope) {
                Some(event) if event.status == FAILED => Ok(self
                    .feed
                    .run(organization_id, event.run_id)
                    .await?
                    .and_then(|run| failed_run_wait(&event, &run))),
                _ => Ok(None),
            },
            _ => Ok(None),
        }
    }

    async fn approval(
        &mut self,
        organization_id: OrganizationId,
        event: &ApprovalRequested,
    ) -> Result<Option<Wait>, CoreError> {
        let run = match event.run_id {
            Some(run_id) => self.feed.run(organization_id, run_id).await?,
            None => None,
        };
        let card = match event.card_id {
            Some(card_id) => self.feed.card(organization_id, card_id).await?,
            None => None,
        };
        let Some(recipient) = approval_recipient(run.as_ref(), card.as_ref()) else {
            return Ok(None);
        };
        let approval = self
            .feed
            .approval(organization_id, event.approval_id)
            .await?;
        Ok(Some(approval_wait(
            event,
            recipient,
            approval.as_ref(),
            card.as_ref(),
        )))
    }

    async fn question(
        &mut self,
        organization_id: OrganizationId,
        event: &CardCommented,
    ) -> Result<Option<Wait>, CoreError> {
        if !event.author.actor.as_deref().is_some_and(is_agent_actor) {
            return Ok(None);
        }
        let Some(card) = self.feed.card(organization_id, event.card_id).await? else {
            return Ok(None);
        };
        let run = match event.run_id {
            Some(run_id) => self.feed.run(organization_id, run_id).await?,
            None => None,
        };
        let body = self
            .feed
            .comment_body(organization_id, event.comment_id)
            .await?;
        Ok(question_wait(event, &card, run.as_ref(), body))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use matos_events::card::CardAuthor;
    use serde_json::json;
    use uuid::Uuid;

    use super::*;
    use crate::domain::notification::{
        Channel, Delivery, NotificationSettings, ports::MockNotificationFeed,
    };

    fn run(status: &str) -> RunFacts {
        RunFacts {
            initiated_by: "initiator".into(),
            status: status.into(),
            card_id: Some(Uuid::now_v7()),
            card_title: Some("Revue sécurité".into()),
        }
    }

    fn card() -> CardFacts {
        CardFacts {
            created_by: "creator".into(),
            title: "Facture".into(),
        }
    }

    fn requested(run_id: Option<Uuid>, card_id: Option<Uuid>) -> ApprovalRequested {
        ApprovalRequested {
            approval_id: Uuid::now_v7(),
            organization_id: Uuid::now_v7(),
            kind: "tool_call".into(),
            requested_by_agent_id: None,
            card_id,
            run_id,
        }
    }

    fn commented(actor: Option<&str>, run_id: Option<Uuid>) -> CardCommented {
        CardCommented {
            card_id: Uuid::now_v7(),
            comment_id: Uuid::now_v7(),
            organization_id: Uuid::now_v7(),
            run_id,
            author: CardAuthor {
                subject: "initiator".into(),
                actor: actor.map(str::to_owned),
            },
        }
    }

    fn finished(status: &str) -> RunFinished {
        RunFinished {
            run_id: Uuid::now_v7(),
            organization_id: Uuid::now_v7(),
            status: status.into(),
            failure: Some("délai dépassé".into()),
        }
    }

    #[test]
    fn an_approval_targets_the_run_initiator_then_the_card_creator() {
        assert_eq!(
            approval_recipient(Some(&run("running")), Some(&card())).as_deref(),
            Some("initiator")
        );
        assert_eq!(
            approval_recipient(None, Some(&card())).as_deref(),
            Some("creator")
        );
        assert_eq!(approval_recipient(None, None), None);
    }

    #[test]
    fn an_approval_wait_carries_the_card_title_a_link_and_its_id() {
        let card_id = Uuid::now_v7();
        let event = requested(None, Some(card_id));
        let facts = ApprovalFacts {
            title: "Écriture demandée".into(),
            detail: json!({"tool": "create_issue", "arguments": {}}),
        };
        let wait = approval_wait(&event, "creator".into(), Some(&facts), Some(&card()));
        assert_eq!(wait.kind, WaitKind::Approval);
        assert_eq!(wait.title, "Facture");
        assert_eq!(wait.link, format!("/tasks/{card_id}"));
        assert_eq!(wait.approval_id, Some(event.approval_id));
        assert_eq!(
            wait.content.as_deref(),
            Some("Écriture demandée\ncreate_issue {}")
        );
        let loose = approval_wait(&requested(None, None), "x".into(), Some(&facts), None);
        assert_eq!(loose.title, "Écriture demandée");
        assert_eq!(loose.link, "/approvals");
    }

    #[test]
    fn a_question_is_an_agent_speaking_to_the_run_initiator() {
        let run_id = Uuid::now_v7();
        let event = commented(Some("agent:iris"), Some(run_id));
        let wait = question_wait(
            &event,
            &card(),
            Some(&run("succeeded")),
            Some("Quel navigateur ?".into()),
        )
        .unwrap();
        assert_eq!(wait.member_subject, "initiator");
        assert_eq!(wait.kind, WaitKind::Question);
        assert_eq!(wait.title, "Facture");
        assert_eq!(wait.content.as_deref(), Some("Quel navigateur ?"));

        let outside = commented(Some("agent:iris"), None);
        assert_eq!(
            question_wait(&outside, &card(), None, None)
                .unwrap()
                .member_subject,
            "creator"
        );
        assert!(question_wait(&event, &card(), Some(&run("failed")), None).is_none());
        assert!(question_wait(&event, &card(), None, None).is_none());
        assert!(question_wait(&commented(None, None), &card(), None, None).is_none());
        assert!(
            question_wait(&commented(Some("matos-captain"), None), &card(), None, None).is_none()
        );
    }

    #[test]
    fn only_a_failed_run_waits_for_its_initiator() {
        let failed = failed_run_wait(&finished("failed"), &run("failed")).unwrap();
        assert_eq!(failed.member_subject, "initiator");
        assert_eq!(failed.kind, WaitKind::FailedRun);
        assert_eq!(failed.title, "Revue sécurité");
        assert_eq!(failed.content.as_deref(), Some("délai dépassé"));
        assert!(failed.link.starts_with("/tasks/"));
        let bare = RunFacts {
            card_id: None,
            card_title: None,
            ..run("failed")
        };
        assert_eq!(
            failed_run_wait(&finished("failed"), &bare).unwrap().link,
            "/inbox"
        );
        assert!(failed_run_wait(&finished("succeeded"), &run("succeeded")).is_none());
        assert!(failed_run_wait(&finished("cancelled"), &run("cancelled")).is_none());
    }

    fn opted_in(member: &str) -> NotificationSettings {
        NotificationSettings {
            slack_user_id: Some("U0123ABCD".into()),
            slack_enabled: true,
            email: Some("m@acme.test".into()),
            email_enabled: true,
            ..NotificationSettings::defaults(OrganizationId::new(), member)
        }
    }

    #[tokio::test]
    async fn a_batch_plans_the_deliveries_and_advances_the_cursor() {
        let failed = EventEnvelope::wrap(&finished("failed"), Utc::now(), None).unwrap();
        let succeeded = EventEnvelope::wrap(&finished("succeeded"), Utc::now(), None).unwrap();
        let last = succeeded.id;
        let failed_id = failed.id;
        let mut feed = MockNotificationFeed::new();
        feed.expect_lock_cursor()
            .withf(|name| name == NOTIFICATION_PROJECTION)
            .returning(|_| Box::pin(async { Ok(Uuid::nil()) }));
        feed.expect_events_after().returning(move |_, _, _| {
            let events = vec![failed.clone(), succeeded.clone()];
            Box::pin(async move { Ok(events) })
        });
        feed.expect_run()
            .times(1)
            .returning(|_, _| Box::pin(async { Ok(Some(run("failed"))) }));
        feed.expect_settings()
            .withf(|_, member| member == "initiator")
            .returning(|_, member| {
                let settings = opted_in(member);
                Box::pin(async move { Ok(Some(settings)) })
            });
        let inserted: Arc<Mutex<Vec<Delivery>>> = Arc::default();
        let sink = Arc::clone(&inserted);
        feed.expect_insert_delivery().returning(move |delivery| {
            sink.lock().unwrap().push(delivery.clone());
            Box::pin(async { Ok(true) })
        });
        feed.expect_advance()
            .times(1)
            .withf(move |name, to| name == NOTIFICATION_PROJECTION && *to == last)
            .returning(|_, _| Box::pin(async { Ok(()) }));
        let read = NotificationPlanner::new(
            feed,
            EnabledChannels {
                email: false,
                slack: true,
            },
        )
        .plan(10, 0, Utc::now())
        .await
        .unwrap();
        assert_eq!(read, 2);
        let inserted = inserted.lock().unwrap();
        assert_eq!(inserted.len(), 1);
        assert_eq!(inserted[0].channel, Channel::Slack);
        assert_eq!(inserted[0].recipient, "U0123ABCD");
        assert_eq!(inserted[0].event_id, failed_id);
        assert_eq!(inserted[0].message.summary, None);
    }

    #[tokio::test]
    async fn without_a_channel_the_cursor_still_moves() {
        let failed = EventEnvelope::wrap(&finished("failed"), Utc::now(), None).unwrap();
        let mut feed = MockNotificationFeed::new();
        feed.expect_lock_cursor()
            .returning(|_| Box::pin(async { Ok(Uuid::nil()) }));
        feed.expect_events_after().returning(move |_, _, _| {
            let events = vec![failed.clone()];
            Box::pin(async move { Ok(events) })
        });
        feed.expect_run().never();
        feed.expect_insert_delivery().never();
        feed.expect_advance()
            .times(1)
            .returning(|_, _| Box::pin(async { Ok(()) }));
        let read = NotificationPlanner::new(feed, EnabledChannels::default())
            .plan(10, 0, Utc::now())
            .await
            .unwrap();
        assert_eq!(read, 1);
    }
}
