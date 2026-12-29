use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId};
use matos_events::EventEnvelope;
use serde_json::Value;
use uuid::Uuid;

use super::{Delivery, EnabledChannels, NotificationSettings};

/// A run as a notification describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFacts {
    pub initiated_by: String,
    pub status: String,
    pub card_id: Option<Uuid>,
    pub card_title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardFacts {
    pub created_by: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ApprovalFacts {
    pub title: String,
    pub detail: Value,
}

/// A member whose Slack account is linked in one organization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedMember {
    pub organization_id: OrganizationId,
    pub member_subject: String,
    /// The member's name, or their subject when unknown.
    pub name: String,
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait NotificationSettingsRepository: Send {
    fn find(
        &mut self,
        organization_id: OrganizationId,
        member: &str,
    ) -> impl Future<Output = Result<Option<NotificationSettings>, CoreError>> + Send;

    fn save(
        &mut self,
        settings: &NotificationSettings,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// The members, in any organization, who enabled Slack with this user id.
    fn slack_members(
        &mut self,
        slack_user_id: &str,
    ) -> impl Future<Output = Result<Vec<LinkedMember>, CoreError>> + Send;

    /// The organization an approval belongs to, whatever the caller.
    fn approval_organization(
        &mut self,
        approval_id: Uuid,
    ) -> impl Future<Output = Result<Option<OrganizationId>, CoreError>> + Send;
}

/// What the planner reads and writes. One instance lives in one transaction,
/// which holds the planner's cursor.
#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait NotificationFeed: Send {
    /// Locks the cursor and returns the last event it read.
    fn lock_cursor(&mut self, name: &str) -> impl Future<Output = Result<Uuid, CoreError>> + Send;

    /// Events after `cursor`, oldest first, that are at least `settle_secs` old.
    fn events_after(
        &mut self,
        cursor: Uuid,
        settle_secs: i64,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<EventEnvelope>, CoreError>> + Send;

    fn advance(
        &mut self,
        name: &str,
        to: Uuid,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn run(
        &mut self,
        organization_id: OrganizationId,
        run_id: Uuid,
    ) -> impl Future<Output = Result<Option<RunFacts>, CoreError>> + Send;

    fn card(
        &mut self,
        organization_id: OrganizationId,
        card_id: Uuid,
    ) -> impl Future<Output = Result<Option<CardFacts>, CoreError>> + Send;

    fn approval(
        &mut self,
        organization_id: OrganizationId,
        approval_id: Uuid,
    ) -> impl Future<Output = Result<Option<ApprovalFacts>, CoreError>> + Send;

    fn comment_body(
        &mut self,
        organization_id: OrganizationId,
        comment_id: Uuid,
    ) -> impl Future<Output = Result<Option<String>, CoreError>> + Send;

    fn settings(
        &mut self,
        organization_id: OrganizationId,
        member: &str,
    ) -> impl Future<Output = Result<Option<NotificationSettings>, CoreError>> + Send;

    /// False when the member already has this delivery for that event.
    fn insert_delivery(
        &mut self,
        delivery: &Delivery,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;
}

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait DeliveryRepository: Send {
    /// Takes the pending deliveries due at `now`, counts one more attempt for
    /// each and pushes their next attempt back by the retry delay, so a
    /// sender that stops midway leaves them to a later pass.
    fn claim_due(
        &mut self,
        now: DateTime<Utc>,
        limit: i64,
    ) -> impl Future<Output = Result<Vec<Delivery>, CoreError>> + Send;

    fn mark_sent(
        &mut self,
        id: Uuid,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    /// Records the error; a delivery out of attempts stops being retried.
    fn mark_failed(
        &mut self,
        id: Uuid,
        error: &str,
        give_up: bool,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}

/// Sends a delivery on its channel.
pub trait NotificationSender: Send + Sync {
    fn channels(&self) -> EnabledChannels;

    fn send(&self, delivery: &Delivery) -> impl Future<Output = Result<(), CoreError>> + Send;
}
