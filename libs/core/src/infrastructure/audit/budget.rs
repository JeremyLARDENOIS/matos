use chrono::{DateTime, Utc};
use matos_common::{AgentId, CardId, ConversationId, CoreError, OrganizationId, RunId};
use matos_macros::repository;
use uuid::Uuid;

use crate::{
    domain::budget::{
        Budget, BudgetOverride, BudgetReservation, BudgetSettings, Limit, ReservationStatus, Spend,
        ports::BudgetRepository,
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

#[repository(domain = Budget, backend = Postgres)]
pub struct PgBudgetRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgBudgetRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

struct BudgetRow {
    id: Uuid,
    organization_id: Uuid,
    agent_id: Option<Uuid>,
    agent_name: Option<String>,
    member_subject: Option<String>,
    member_name: Option<String>,
    monthly_limit_cents: i64,
    alert_threshold_percent: i16,
    override_cents: i64,
    updated_by: String,
    updated_at: DateTime<Utc>,
}

impl From<BudgetRow> for Budget {
    fn from(row: BudgetRow) -> Self {
        Self {
            id: row.id,
            organization_id: OrganizationId(row.organization_id),
            agent_id: row.agent_id.map(AgentId),
            agent_name: row.agent_name,
            member_subject: row.member_subject,
            member_name: row.member_name,
            limit: Limit {
                monthly_limit_cents: row.monthly_limit_cents,
                alert_threshold_percent: row.alert_threshold_percent,
            },
            override_cents: row.override_cents,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        }
    }
}

impl BudgetRepository for PgBudgetRepository<'_> {
    async fn list(&mut self, organization_id: OrganizationId) -> Result<Vec<Budget>, CoreError> {
        let mut tx = self.tx.lock().await;
        Ok(sqlx::query_as!(
            BudgetRow,
            r#"
            SELECT b.id, b.organization_id, b.agent_id, a.name AS "agent_name?",
                   b.member_subject, m.name AS "member_name?",
                   b.monthly_limit_cents, b.alert_threshold_percent,
                   COALESCE((SELECT sum(o.extra_cents) FROM budget_overrides o
                             WHERE o.budget_id = b.id AND o.expires_at > now()), 0)::bigint AS "override_cents!",
                   b.updated_by, b.updated_at
            FROM budgets b
            LEFT JOIN agents a ON a.id = b.agent_id
            LEFT JOIN members m ON m.organization_id = b.organization_id AND m.subject = b.member_subject
            WHERE b.organization_id = $1
            "#,
            organization_id.0,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Budget::from)
        .collect())
    }

    async fn all(&mut self) -> Result<Vec<Budget>, CoreError> {
        let mut tx = self.tx.lock().await;
        Ok(sqlx::query_as!(
            BudgetRow,
            r#"
            SELECT b.id, b.organization_id, b.agent_id, a.name AS "agent_name?",
                   b.member_subject, m.name AS "member_name?",
                   b.monthly_limit_cents, b.alert_threshold_percent,
                   COALESCE((SELECT sum(o.extra_cents) FROM budget_overrides o
                             WHERE o.budget_id = b.id AND o.expires_at > now()), 0)::bigint AS "override_cents!",
                   b.updated_by, b.updated_at
            FROM budgets b
            LEFT JOIN agents a ON a.id = b.agent_id
            LEFT JOIN members m ON m.organization_id = b.organization_id AND m.subject = b.member_subject
            ORDER BY b.organization_id, b.id
            "#,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Budget::from)
        .collect())
    }

    async fn find(
        &mut self,
        organization_id: OrganizationId,
        id: Uuid,
    ) -> Result<Option<Budget>, CoreError> {
        let mut tx = self.tx.lock().await;
        Ok(sqlx::query_as!(
            BudgetRow,
            r#"
            SELECT b.id, b.organization_id, b.agent_id, a.name AS "agent_name?",
                   b.member_subject, m.name AS "member_name?",
                   b.monthly_limit_cents, b.alert_threshold_percent,
                   COALESCE((SELECT sum(o.extra_cents) FROM budget_overrides o
                             WHERE o.budget_id = b.id AND o.expires_at > now()), 0)::bigint AS "override_cents!",
                   b.updated_by, b.updated_at
            FROM budgets b
            LEFT JOIN agents a ON a.id = b.agent_id
            LEFT JOIN members m ON m.organization_id = b.organization_id AND m.subject = b.member_subject
            WHERE b.organization_id = $1 AND b.id = $2
            "#,
            organization_id.0,
            id,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Budget::from))
    }

    async fn replace(
        &mut self,
        organization_id: OrganizationId,
        settings: &BudgetSettings,
        by: &str,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let kept_agents: Vec<Uuid> = settings.agents.iter().map(|(agent, _)| agent.0).collect();
        let kept_members = settings.member_subjects();
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            DELETE FROM budgets
            WHERE organization_id = $1
              AND ((agent_id IS NULL AND member_subject IS NULL AND NOT $2)
                   OR (agent_id IS NOT NULL AND agent_id <> ALL($3))
                   OR (member_subject IS NOT NULL AND member_subject <> ALL($4)))
            "#,
            organization_id.0,
            settings.organization.is_some(),
            &kept_agents,
            &kept_members,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if let Some(limit) = settings.organization {
            sqlx::query!(
                r#"
                INSERT INTO budgets (id, organization_id, agent_id, monthly_limit_cents,
                                     alert_threshold_percent, updated_by, updated_at)
                VALUES ($1, $2, NULL, $3, $4, $5, $6)
                ON CONFLICT (organization_id) WHERE agent_id IS NULL AND member_subject IS NULL
                DO UPDATE SET monthly_limit_cents = EXCLUDED.monthly_limit_cents,
                              alert_threshold_percent = EXCLUDED.alert_threshold_percent,
                              updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at
                "#,
                Uuid::now_v7(),
                organization_id.0,
                limit.monthly_limit_cents,
                limit.alert_threshold_percent,
                by,
                now,
            )
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        }
        for (agent, limit) in &settings.agents {
            sqlx::query!(
                r#"
                INSERT INTO budgets (id, organization_id, agent_id, monthly_limit_cents,
                                     alert_threshold_percent, updated_by, updated_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7)
                ON CONFLICT (organization_id, agent_id) WHERE agent_id IS NOT NULL
                DO UPDATE SET monthly_limit_cents = EXCLUDED.monthly_limit_cents,
                              alert_threshold_percent = EXCLUDED.alert_threshold_percent,
                              updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at
                "#,
                Uuid::now_v7(),
                organization_id.0,
                agent.0,
                limit.monthly_limit_cents,
                limit.alert_threshold_percent,
                by,
                now,
            )
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        }
        for (member, limit) in &settings.members {
            sqlx::query!(
                r#"
                INSERT INTO budgets (id, organization_id, member_subject, monthly_limit_cents,
                                     alert_threshold_percent, updated_by, updated_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7)
                ON CONFLICT (organization_id, member_subject) WHERE member_subject IS NOT NULL
                DO UPDATE SET monthly_limit_cents = EXCLUDED.monthly_limit_cents,
                              alert_threshold_percent = EXCLUDED.alert_threshold_percent,
                              updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at
                "#,
                Uuid::now_v7(),
                organization_id.0,
                member,
                limit.monthly_limit_cents,
                limit.alert_threshold_percent,
                by,
                now,
            )
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        }
        Ok(())
    }

    async fn count_members(
        &mut self,
        organization_id: OrganizationId,
        subjects: &[String],
    ) -> Result<i64, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM members WHERE organization_id = $1 AND subject = ANY($2)"#,
            organization_id.0,
            subjects,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn count_agents(
        &mut self,
        organization_id: OrganizationId,
        agents: &[AgentId],
    ) -> Result<i64, CoreError> {
        let ids: Vec<Uuid> = agents.iter().map(|id| id.0).collect();
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"SELECT count(*) AS "count!" FROM agents WHERE organization_id = $1 AND id = ANY($2)"#,
            organization_id.0,
            &ids,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn spend(
        &mut self,
        organization_id: OrganizationId,
        month: DateTime<Utc>,
    ) -> Result<Spend, CoreError> {
        let mut tx = self.tx.lock().await;
        let total_micros = sqlx::query_scalar!(
            r#"SELECT budget_spend($1, NULL, $2) AS "total!""#,
            organization_id.0,
            month,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let by_agent = sqlx::query!(
            r#"
            SELECT b.agent_id AS "agent_id!", budget_spend(b.organization_id, b.agent_id, $2) AS "spent!"
            FROM budgets b
            WHERE b.organization_id = $1 AND b.agent_id IS NOT NULL
            "#,
            organization_id.0,
            month,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(|row| (AgentId(row.agent_id), row.spent))
        .collect();
        let by_member = sqlx::query!(
            r#"
            SELECT b.member_subject AS "member_subject!",
                   budget_spend(b.organization_id, NULL, $2, b.member_subject) AS "spent!"
            FROM budgets b
            WHERE b.organization_id = $1 AND b.member_subject IS NOT NULL
            "#,
            organization_id.0,
            month,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(|row| (row.member_subject, row.spent))
        .collect();
        Ok(Spend {
            total_micros,
            by_agent,
            by_member,
        })
    }

    async fn reserved(
        &mut self,
        organization_id: OrganizationId,
        month: DateTime<Utc>,
    ) -> Result<i64, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT COALESCE(sum(COALESCE(actual_micros, estimate_micros)), 0)::bigint AS "reserved!"
            FROM budget_reservations
            WHERE organization_id = $1
              AND status = 'reserved'
              AND created_at >= budget_month_start($2)
              AND created_at < ((budget_month_start($2) AT TIME ZONE 'UTC') + INTERVAL '1 month') AT TIME ZONE 'UTC'
            "#,
            organization_id.0,
            month,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn reserve(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        seq: Option<i32>,
        estimate_micros: i64,
    ) -> Result<BudgetReservation, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query!(
            r#"
            INSERT INTO budget_reservations (organization_id, run_id, seq, estimate_micros)
            VALUES ($1, $2, $3, $4)
            RETURNING id, status
            "#,
            organization_id.0,
            run_id.0,
            seq,
            estimate_micros,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(BudgetReservation {
            id: row.id,
            status: ReservationStatus::try_from(row.status.as_str())?,
        })
    }

    async fn reserve_for_conversation(
        &mut self,
        organization_id: OrganizationId,
        conversation_id: ConversationId,
        estimate_micros: i64,
    ) -> Result<BudgetReservation, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query!(
            r#"
            INSERT INTO budget_reservations (organization_id, conversation_id, estimate_micros)
            VALUES ($1, $2, $3)
            RETURNING id, status
            "#,
            organization_id.0,
            conversation_id.0,
            estimate_micros,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(BudgetReservation {
            id: row.id,
            status: ReservationStatus::try_from(row.status.as_str())?,
        })
    }

    async fn reserve_for_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        estimate_micros: i64,
    ) -> Result<BudgetReservation, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query!(
            r#"
            INSERT INTO budget_reservations (organization_id, card_id, estimate_micros)
            VALUES ($1, $2, $3)
            RETURNING id, status
            "#,
            organization_id.0,
            card_id.0,
            estimate_micros,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(BudgetReservation {
            id: row.id,
            status: ReservationStatus::try_from(row.status.as_str())?,
        })
    }

    async fn settle(&mut self, id: Uuid, actual_micros: i64) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE budget_reservations SET actual_micros = $2
             WHERE id = $1 AND status = 'reserved' AND actual_micros IS NULL",
            id,
            actual_micros.max(0),
        )
        .execute(&mut ***tx)
        .await
        .map(|done| done.rows_affected() == 1)
        .map_err(map_sqlx_error)
    }

    async fn release(&mut self, id: Uuid, now: DateTime<Utc>) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE budget_reservations SET status = 'released', released_at = $2
             WHERE id = $1 AND status = 'reserved'",
            id,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn release_step(
        &mut self,
        run_id: RunId,
        seq: i32,
        now: DateTime<Utc>,
    ) -> Result<u64, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE budget_reservations SET status = 'released', released_at = $3
             WHERE run_id = $1 AND seq = $2 AND status = 'reserved'",
            run_id.0,
            seq,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map(|done| done.rows_affected())
        .map_err(map_sqlx_error)
    }

    async fn release_run(&mut self, run_id: RunId, now: DateTime<Utc>) -> Result<u64, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE budget_reservations SET status = 'released', released_at = $2
             WHERE run_id = $1 AND status IN ('reserved', 'refused')",
            run_id.0,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map(|done| done.rows_affected())
        .map_err(map_sqlx_error)
    }

    async fn release_stale(
        &mut self,
        before: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<u64, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE budget_reservations r
            SET status = 'released', released_at = $2
            WHERE r.status = 'reserved'
              AND r.created_at < $1
              AND (r.conversation_id IS NOT NULL
                   OR r.card_id IS NOT NULL
                   OR EXISTS (SELECT 1 FROM runs
                              WHERE runs.id = r.run_id
                                AND runs.status IN ('succeeded', 'failed', 'cancelled')))
            "#,
            before,
            now,
        )
        .execute(&mut ***tx)
        .await
        .map(|done| done.rows_affected())
        .map_err(map_sqlx_error)
    }

    async fn has_refusal(&mut self, run_id: RunId) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"SELECT EXISTS (
                SELECT 1 FROM budget_reservations WHERE run_id = $1 AND status = 'refused'
            ) AS "refused!""#,
            run_id.0,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn grant(&mut self, grant: &BudgetOverride) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO budget_overrides (id, budget_id, extra_cents, reason, granted_by, created_at, expires_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            "#,
            grant.id,
            grant.budget_id,
            grant.extra_cents,
            grant.reason,
            grant.granted_by,
            grant.created_at,
            grant.expires_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn overrides(
        &mut self,
        organization_id: OrganizationId,
        at: DateTime<Utc>,
    ) -> Result<Vec<BudgetOverride>, CoreError> {
        let mut tx = self.tx.lock().await;
        Ok(sqlx::query!(
            r#"
            SELECT o.id, o.budget_id, o.extra_cents, o.reason, o.granted_by, o.created_at, o.expires_at
            FROM budget_overrides o
            JOIN budgets b ON b.id = o.budget_id
            WHERE b.organization_id = $1 AND o.expires_at > $2
            ORDER BY o.created_at DESC, o.id DESC
            "#,
            organization_id.0,
            at,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(|row| BudgetOverride {
            id: row.id,
            budget_id: row.budget_id,
            extra_cents: row.extra_cents,
            reason: row.reason,
            granted_by: row.granted_by,
            created_at: row.created_at,
            expires_at: row.expires_at,
        })
        .collect())
    }

    async fn paused_runs(&mut self, budget: &Budget) -> Result<Vec<RunId>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT r.id
            FROM runs r
            LEFT JOIN agent_tasks t ON t.run_id = r.id
            WHERE r.organization_id = $1
              AND r.status = 'paused'
              AND r.paused_reason = 'budget'
              AND ($2::uuid IS NULL OR t.agent_id = $2)
            ORDER BY r.created_at, r.id
            "#,
            budget.organization_id.0,
            budget.agent_id.map(|agent| agent.0),
        )
        .fetch_all(&mut ***tx)
        .await
        .map(|ids| ids.into_iter().map(RunId).collect())
        .map_err(map_sqlx_error)
    }

    async fn record_alert(
        &mut self,
        budget_id: Uuid,
        month: DateTime<Utc>,
        level: i16,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "INSERT INTO budget_alerts (budget_id, month, level) VALUES ($1, $2, $3)
             ON CONFLICT DO NOTHING",
            budget_id,
            month,
            level,
        )
        .execute(&mut ***tx)
        .await
        .map(|done| done.rows_affected() == 1)
        .map_err(map_sqlx_error)
    }

    async fn managers(&mut self, budget_id: Uuid) -> Result<Vec<String>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT manager AS "manager!" FROM (
                SELECT updated_by AS manager FROM budgets WHERE id = $1
                UNION
                SELECT granted_by FROM budget_overrides WHERE budget_id = $1
            ) managers
            ORDER BY manager
            "#,
            budget_id,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }
}
