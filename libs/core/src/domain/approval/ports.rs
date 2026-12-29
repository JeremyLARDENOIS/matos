use chrono::{DateTime, Utc};
use matos_common::{
    AgentId, ApprovalEnvelopeId, ApprovalId, CardId, CoreError, OrganizationId, RunId,
};

use super::{Approval, ApprovalStatus, ToolGrant, envelope::ApprovalEnvelope};

#[cfg_attr(any(test, feature = "mock"), mockall::automock)]
pub trait ApprovalRepository: Send {
    fn insert(&mut self, approval: &Approval)
    -> impl Future<Output = Result<(), CoreError>> + Send;

    fn find(
        &mut self,
        organization_id: OrganizationId,
        id: ApprovalId,
    ) -> impl Future<Output = Result<Option<Approval>, CoreError>> + Send;

    /// The pending request for the same call on the same card, if any.
    fn find_pending_tool_call(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        tool: &str,
        arguments_hash: &str,
    ) -> impl Future<Output = Result<Option<Approval>, CoreError>> + Send;

    /// Expires the plans still waiting on the card, so a newer one replaces
    /// them; the number expired.
    fn expire_pending_changes(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> impl Future<Output = Result<u64, CoreError>> + Send;

    /// The approved plan a change run was started to carry out.
    fn applied_change(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
    ) -> impl Future<Output = Result<Option<Approval>, CoreError>> + Send;

    /// Records the decision of an approval still pending in storage; false
    /// when another decision got there first.
    fn save_decision(
        &mut self,
        approval: &Approval,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Links an approved approval to the run that resumes it; false when it
    /// is linked already.
    fn mark_resumed(
        &mut self,
        organization_id: OrganizationId,
        id: ApprovalId,
        run_id: RunId,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    fn insert_grant(
        &mut self,
        grant: &ToolGrant,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn grant_for_run(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
    ) -> impl Future<Output = Result<Option<ToolGrant>, CoreError>> + Send;

    /// Spends the grant; false when it was spent already.
    fn use_grant(
        &mut self,
        organization_id: OrganizationId,
        approval_id: ApprovalId,
        run_id: RunId,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Newest first; `status` of `None` lists every approval.
    fn list(
        &mut self,
        organization_id: OrganizationId,
        status: Option<ApprovalStatus>,
    ) -> impl Future<Output = Result<Vec<Approval>, CoreError>> + Send;

    fn count_pending(
        &mut self,
        organization_id: OrganizationId,
    ) -> impl Future<Output = Result<i64, CoreError>> + Send;

    fn insert_envelope(
        &mut self,
        envelope: &ApprovalEnvelope,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;

    fn find_envelope(
        &mut self,
        organization_id: OrganizationId,
        id: ApprovalEnvelopeId,
    ) -> impl Future<Output = Result<Option<ApprovalEnvelope>, CoreError>> + Send;

    /// Newest first; only the envelopes that can still cover a call unless
    /// `include_inactive`.
    fn list_envelopes(
        &mut self,
        organization_id: OrganizationId,
        include_inactive: bool,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<Vec<ApprovalEnvelope>, CoreError>> + Send;

    /// The envelopes of the member's runs of the agent that can still cover a
    /// call, the soonest to expire first.
    fn covering_envelopes(
        &mut self,
        organization_id: OrganizationId,
        agent_id: AgentId,
        member: &str,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<Vec<ApprovalEnvelope>, CoreError>> + Send;

    /// Spends one call of the envelope in a single conditional update; false
    /// when it is spent, revoked or expired.
    fn consume_envelope(
        &mut self,
        organization_id: OrganizationId,
        id: ApprovalEnvelopeId,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// False when the envelope is revoked already or does not exist.
    fn revoke_envelope(
        &mut self,
        organization_id: OrganizationId,
        id: ApprovalEnvelopeId,
        by: &str,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<bool, CoreError>> + Send;

    /// Marks `expired` every approval still pending whose time is up.
    fn expire_due(
        &mut self,
        now: DateTime<Utc>,
    ) -> impl Future<Output = Result<Vec<Approval>, CoreError>> + Send;
}
