use chrono::{DateTime, Utc};
use matos_common::{
    AgentId, ApprovalEnvelopeId, ApprovalId, CardId, CoreError, OrganizationId, RunId,
};
use matos_macros::repository;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    domain::approval::{
        Approval, ApprovalKind, ApprovalStatus, ToolGrant,
        envelope::{ApprovalEnvelope, EnvelopeLimits, ToolPattern},
        ports::ApprovalRepository,
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

const LIST_LIMIT: i64 = 200;

#[repository(domain = Approval, backend = Postgres)]
pub struct PgApprovalRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgApprovalRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl ApprovalRepository for PgApprovalRepository<'_> {
    async fn insert(&mut self, approval: &Approval) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO approvals (
                id, organization_id, kind, title, detail, requested_by_agent_id, card_id, run_id,
                status, decided_by, decided_at, decision_note, created_at, arguments_hash,
                resumed_run_id, expires_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)
            "#,
            approval.id.0,
            approval.organization_id.0,
            approval.kind.as_str(),
            approval.title,
            approval.detail,
            approval.requested_by_agent_id.map(|id| id.0),
            approval.card_id.map(|id| id.0),
            approval.run_id.map(|id| id.0),
            approval.status.as_str(),
            approval.decided_by,
            approval.decided_at,
            approval.decision_note,
            approval.created_at,
            approval.arguments_hash,
            approval.resumed_run_id.map(|id| id.0),
            approval.expires_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn find(
        &mut self,
        organization_id: OrganizationId,
        id: ApprovalId,
    ) -> Result<Option<Approval>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ApprovalRow,
            r#"
            SELECT id, organization_id, kind, title, detail, requested_by_agent_id, card_id,
                   run_id, status, decided_by, decided_at, decision_note, created_at,
                   arguments_hash, resumed_run_id, expires_at
            FROM approvals
            WHERE organization_id = $1 AND id = $2
            "#,
            organization_id.0,
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Approval::try_from)
        .transpose()
    }

    async fn find_pending_tool_call(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        tool: &str,
        arguments_hash: &str,
    ) -> Result<Option<Approval>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ApprovalRow,
            r#"
            SELECT id, organization_id, kind, title, detail, requested_by_agent_id, card_id,
                   run_id, status, decided_by, decided_at, decision_note, created_at,
                   arguments_hash, resumed_run_id, expires_at
            FROM approvals
            WHERE organization_id = $1 AND card_id = $2 AND status = 'pending'
              AND kind = 'tool_call' AND detail ->> 'tool' = $3 AND arguments_hash = $4
            ORDER BY created_at
            LIMIT 1
            "#,
            organization_id.0,
            card_id.0,
            tool,
            arguments_hash,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Approval::try_from)
        .transpose()
    }

    async fn expire_pending_changes(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<u64, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE approvals SET status = 'expired'
            WHERE organization_id = $1 AND card_id = $2 AND status = 'pending'
              AND kind = 'repository_change'
            "#,
            organization_id.0,
            card_id.0,
        )
        .execute(&mut ***tx)
        .await
        .map(|done| done.rows_affected())
        .map_err(map_sqlx_error)
    }

    async fn applied_change(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
    ) -> Result<Option<Approval>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ApprovalRow,
            r#"
            SELECT id, organization_id, kind, title, detail, requested_by_agent_id, card_id,
                   run_id, status, decided_by, decided_at, decision_note, created_at,
                   arguments_hash, resumed_run_id, expires_at
            FROM approvals
            WHERE organization_id = $1 AND resumed_run_id = $2 AND kind = 'repository_change'
              AND status = 'approved'
            "#,
            organization_id.0,
            run_id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Approval::try_from)
        .transpose()
    }

    async fn mark_resumed(
        &mut self,
        organization_id: OrganizationId,
        id: ApprovalId,
        run_id: RunId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        let updated = sqlx::query!(
            r#"
            UPDATE approvals
            SET resumed_run_id = $3
            WHERE organization_id = $1 AND id = $2 AND status = 'approved'
              AND resumed_run_id IS NULL
            "#,
            organization_id.0,
            id.0,
            run_id.0,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn insert_grant(&mut self, grant: &ToolGrant) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO approval_grants (
                approval_id, organization_id, run_id, tool, arguments_hash, used_at, created_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            "#,
            grant.approval_id.0,
            grant.organization_id.0,
            grant.run_id.0,
            grant.tool,
            grant.arguments_hash,
            grant.used_at,
            grant.created_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn grant_for_run(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
    ) -> Result<Option<ToolGrant>, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query!(
            r#"
            SELECT approval_id, tool, arguments_hash, used_at, created_at
            FROM approval_grants
            WHERE organization_id = $1 AND run_id = $2
            ORDER BY created_at
            LIMIT 1
            "#,
            organization_id.0,
            run_id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(row.map(|row| ToolGrant {
            approval_id: ApprovalId(row.approval_id),
            organization_id,
            run_id,
            tool: row.tool,
            arguments_hash: row.arguments_hash,
            used_at: row.used_at,
            created_at: row.created_at,
        }))
    }

    async fn use_grant(
        &mut self,
        organization_id: OrganizationId,
        approval_id: ApprovalId,
        run_id: RunId,
        now: DateTime<Utc>,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        let updated = sqlx::query!(
            r#"
            UPDATE approval_grants
            SET used_at = $4
            WHERE organization_id = $1 AND approval_id = $2 AND run_id = $3 AND used_at IS NULL
            "#,
            organization_id.0,
            approval_id.0,
            run_id.0,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn save_decision(&mut self, approval: &Approval) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        let updated = sqlx::query!(
            r#"
            UPDATE approvals
            SET status = $3, decided_by = $4, decided_at = $5, decision_note = $6
            WHERE organization_id = $1 AND id = $2 AND status = 'pending'
            "#,
            approval.organization_id.0,
            approval.id.0,
            approval.status.as_str(),
            approval.decided_by,
            approval.decided_at,
            approval.decision_note,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn list(
        &mut self,
        organization_id: OrganizationId,
        status: Option<ApprovalStatus>,
    ) -> Result<Vec<Approval>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ApprovalRow,
            r#"
            SELECT id, organization_id, kind, title, detail, requested_by_agent_id, card_id,
                   run_id, status, decided_by, decided_at, decision_note, created_at,
                   arguments_hash, resumed_run_id, expires_at
            FROM approvals
            WHERE organization_id = $1 AND ($2::text IS NULL OR status = $2)
            ORDER BY created_at DESC, id DESC
            LIMIT $3
            "#,
            organization_id.0,
            status.map(ApprovalStatus::as_str),
            LIST_LIMIT,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Approval::try_from)
        .collect()
    }

    async fn count_pending(&mut self, organization_id: OrganizationId) -> Result<i64, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT count(*) AS "count!"
            FROM approvals
            WHERE organization_id = $1 AND status = 'pending'
            "#,
            organization_id.0,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn insert_envelope(&mut self, envelope: &ApprovalEnvelope) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let tools: Vec<String> = envelope
            .tools
            .iter()
            .map(|tool| tool.as_str().to_owned())
            .collect();
        sqlx::query!(
            r#"
            INSERT INTO approval_envelopes (
                id, organization_id, agent_id, member, tools, max_calls, used_calls, expires_at,
                created_by, created_at, revoked_at, revoked_by
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            "#,
            envelope.id.0,
            envelope.organization_id.0,
            envelope.agent_id.0,
            envelope.member,
            &tools,
            envelope.limits.max_calls(),
            envelope.used_calls,
            envelope.limits.expires_at(),
            envelope.created_by,
            envelope.created_at,
            envelope.revoked_at,
            envelope.revoked_by,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn find_envelope(
        &mut self,
        organization_id: OrganizationId,
        id: ApprovalEnvelopeId,
    ) -> Result<Option<ApprovalEnvelope>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            EnvelopeRow,
            r#"
            SELECT id, organization_id, agent_id, member, tools, max_calls, used_calls, expires_at,
                   created_by, created_at, revoked_at, revoked_by
            FROM approval_envelopes
            WHERE organization_id = $1 AND id = $2
            "#,
            organization_id.0,
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(ApprovalEnvelope::try_from)
        .transpose()
    }

    async fn list_envelopes(
        &mut self,
        organization_id: OrganizationId,
        include_inactive: bool,
        now: DateTime<Utc>,
    ) -> Result<Vec<ApprovalEnvelope>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            EnvelopeRow,
            r#"
            SELECT id, organization_id, agent_id, member, tools, max_calls, used_calls, expires_at,
                   created_by, created_at, revoked_at, revoked_by
            FROM approval_envelopes
            WHERE organization_id = $1
              AND ($2 OR (revoked_at IS NULL AND expires_at > $3 AND used_calls < max_calls))
            ORDER BY created_at DESC, id DESC
            LIMIT $4
            "#,
            organization_id.0,
            include_inactive,
            now,
            LIST_LIMIT,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(ApprovalEnvelope::try_from)
        .collect()
    }

    async fn covering_envelopes(
        &mut self,
        organization_id: OrganizationId,
        agent_id: AgentId,
        member: &str,
        now: DateTime<Utc>,
    ) -> Result<Vec<ApprovalEnvelope>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            EnvelopeRow,
            r#"
            SELECT id, organization_id, agent_id, member, tools, max_calls, used_calls, expires_at,
                   created_by, created_at, revoked_at, revoked_by
            FROM approval_envelopes
            WHERE organization_id = $1 AND agent_id = $2 AND member = $3
              AND revoked_at IS NULL AND expires_at > $4 AND used_calls < max_calls
            ORDER BY expires_at, id
            "#,
            organization_id.0,
            agent_id.0,
            member,
            now,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(ApprovalEnvelope::try_from)
        .collect()
    }

    async fn consume_envelope(
        &mut self,
        organization_id: OrganizationId,
        id: ApprovalEnvelopeId,
        now: DateTime<Utc>,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        let spent = sqlx::query_scalar!(
            r#"
            UPDATE approval_envelopes
            SET used_calls = used_calls + 1
            WHERE organization_id = $1 AND id = $2
              AND used_calls < max_calls AND revoked_at IS NULL AND expires_at > $3
            RETURNING used_calls
            "#,
            organization_id.0,
            id.0,
            now,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(spent.is_some())
    }

    async fn revoke_envelope(
        &mut self,
        organization_id: OrganizationId,
        id: ApprovalEnvelopeId,
        by: &str,
        now: DateTime<Utc>,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        let updated = sqlx::query!(
            r#"
            UPDATE approval_envelopes
            SET revoked_at = $3, revoked_by = $4
            WHERE organization_id = $1 AND id = $2 AND revoked_at IS NULL
            "#,
            organization_id.0,
            id.0,
            now,
            by,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn expire_due(&mut self, now: DateTime<Utc>) -> Result<Vec<Approval>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ApprovalRow,
            r#"
            UPDATE approvals
            SET status = 'expired'
            WHERE status = 'pending' AND expires_at <= $1
            RETURNING id, organization_id, kind, title, detail, requested_by_agent_id, card_id,
                      run_id, status, decided_by, decided_at, decision_note, created_at,
                      arguments_hash, resumed_run_id, expires_at
            "#,
            now,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Approval::try_from)
        .collect()
    }
}

struct ApprovalRow {
    id: Uuid,
    organization_id: Uuid,
    kind: String,
    title: String,
    detail: Value,
    requested_by_agent_id: Option<Uuid>,
    card_id: Option<Uuid>,
    run_id: Option<Uuid>,
    status: String,
    decided_by: Option<String>,
    decided_at: Option<DateTime<Utc>>,
    decision_note: Option<String>,
    created_at: DateTime<Utc>,
    arguments_hash: Option<String>,
    resumed_run_id: Option<Uuid>,
    expires_at: DateTime<Utc>,
}

impl TryFrom<ApprovalRow> for Approval {
    type Error = CoreError;

    fn try_from(row: ApprovalRow) -> Result<Self, Self::Error> {
        let stored =
            |error: CoreError| CoreError::Internal(format!("stored approval {}: {error}", row.id));
        Ok(Self {
            id: ApprovalId(row.id),
            organization_id: OrganizationId(row.organization_id),
            kind: ApprovalKind::try_from(row.kind.as_str()).map_err(stored)?,
            title: row.title,
            detail: row.detail,
            requested_by_agent_id: row.requested_by_agent_id.map(AgentId),
            card_id: row.card_id.map(CardId),
            run_id: row.run_id.map(RunId),
            status: ApprovalStatus::try_from(row.status.as_str()).map_err(stored)?,
            decided_by: row.decided_by,
            decided_at: row.decided_at,
            decision_note: row.decision_note,
            created_at: row.created_at,
            arguments_hash: row.arguments_hash,
            resumed_run_id: row.resumed_run_id.map(RunId),
            expires_at: row.expires_at,
        })
    }
}

struct EnvelopeRow {
    id: Uuid,
    organization_id: Uuid,
    agent_id: Uuid,
    member: String,
    tools: Vec<String>,
    max_calls: i32,
    used_calls: i32,
    expires_at: DateTime<Utc>,
    created_by: String,
    created_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
    revoked_by: Option<String>,
}

impl TryFrom<EnvelopeRow> for ApprovalEnvelope {
    type Error = CoreError;

    fn try_from(row: EnvelopeRow) -> Result<Self, Self::Error> {
        let stored = |error: CoreError| {
            CoreError::Internal(format!("stored approval envelope {}: {error}", row.id))
        };
        let limits = EnvelopeLimits::try_new(row.max_calls, row.expires_at, row.created_at)
            .map_err(stored)?;
        let tools = row
            .tools
            .iter()
            .map(|tool| ToolPattern::try_from(tool.clone()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(stored)?;
        Ok(Self {
            id: ApprovalEnvelopeId(row.id),
            organization_id: OrganizationId(row.organization_id),
            agent_id: AgentId(row.agent_id),
            member: row.member,
            tools,
            limits,
            used_calls: row.used_calls,
            created_by: row.created_by,
            created_at: row.created_at,
            revoked_at: row.revoked_at,
            revoked_by: row.revoked_by,
        })
    }
}
