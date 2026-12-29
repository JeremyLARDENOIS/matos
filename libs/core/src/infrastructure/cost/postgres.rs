use matos_common::{AgentId, CardId, CoreError, OrganizationId, ProjectId};
use matos_macros::repository;

use crate::{
    domain::cost::{
        AgentRef, AgentRow, CardFlow, CostFilter, DaySpend, Period, ProjectAgentRow, Spent,
        TaskAgentRow, UserModelRow, ports::CostRepository,
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

#[repository(domain = Cost, backend = Postgres)]
pub struct PgCostRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgCostRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

fn agent_ref(id: Option<uuid::Uuid>, name: String) -> AgentRef {
    AgentRef {
        id: id.map(AgentId),
        name,
    }
}

fn spent(input_tokens: i64, output_tokens: i64, cost_micros: i64) -> Spent {
    Spent {
        input_tokens,
        output_tokens,
        cost_micros,
    }
}

impl CostRepository for PgCostRepository<'_> {
    async fn project_rows(
        &mut self,
        organization_id: OrganizationId,
        period: &Period,
        filter: &CostFilter,
    ) -> Result<Vec<ProjectAgentRow>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            WITH run_rows AS (
            SELECT p.id AS project_id, p.name AS project_name,
                   a.id AS agent_id, COALESCE(a.name, s.agent, 'unknown') AS agent_name,
                   count(DISTINCT s.run_id) AS runs,
                   COALESCE(sum(s.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(s.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(s.cost_micros), 0)::bigint AS cost_micros
            FROM run_steps s
            JOIN runs r ON r.id = s.run_id AND r.organization_id = s.organization_id
            LEFT JOIN agent_tasks t ON t.run_id = s.run_id AND t.organization_id = s.organization_id
            LEFT JOIN agents a ON a.id = t.agent_id AND a.organization_id = s.organization_id
            LEFT JOIN cards c ON c.id = r.card_id AND c.organization_id = s.organization_id
            LEFT JOIN transcripts tr ON tr.id = r.transcript_id AND tr.organization_id = s.organization_id
            LEFT JOIN projects p ON p.id = COALESCE(c.project_id, tr.project_id)
                 AND p.organization_id = s.organization_id
            WHERE s.organization_id = $1 AND s.started_at >= $2 AND s.started_at < $3
              AND ($4::uuid IS NULL OR a.id = $4) AND ($5::uuid IS NULL OR r.card_id = $5)
            GROUP BY p.id, p.name, a.id, COALESCE(a.name, s.agent, 'unknown')
            ),
            captain_rows AS (
            SELECT NULL::uuid AS project_id, NULL::text AS project_name,
                   NULL::uuid AS agent_id, 'Captain'::text AS agent_name,
                   count(DISTINCT c.conversation_id) AS runs,
                   COALESCE(sum(c.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(c.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(c.cost_micros), 0)::bigint AS cost_micros
            FROM conversation_costs c
            WHERE c.organization_id = $1 AND c.created_at >= $2 AND c.created_at < $3
              AND $4::uuid IS NULL AND $5::uuid IS NULL
            HAVING count(*) > 0
            ),
            router_rows AS (
            SELECT NULL::uuid AS project_id, NULL::text AS project_name,
                   NULL::uuid AS agent_id, 'Router'::text AS agent_name,
                   count(*) AS runs,
                   COALESCE(sum(g.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(g.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(g.cost_micros), 0)::bigint AS cost_micros
            FROM card_routings g
            WHERE g.organization_id = $1 AND g.created_at >= $2 AND g.created_at < $3
              AND g.router_model IS NOT NULL
              AND $4::uuid IS NULL AND ($5::uuid IS NULL OR g.card_id = $5)
            HAVING count(*) > 0
            )
            SELECT project_id AS "project_id?", project_name AS "project_name?",
                   agent_id AS "agent_id?", agent_name AS "agent_name!",
                   runs AS "runs!", input_tokens AS "input_tokens!",
                   output_tokens AS "output_tokens!", cost_micros AS "cost_micros!"
            FROM (SELECT * FROM run_rows UNION ALL SELECT * FROM captain_rows
                  UNION ALL SELECT * FROM router_rows) u
            ORDER BY 8 DESC, project_name, 4, agent_id
            "#,
            organization_id.0,
            period.from(),
            period.to(),
            filter.agent.map(|id| id.0),
            filter.card.map(|id| id.0),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(rows
            .into_iter()
            .map(|row| ProjectAgentRow {
                project_id: row.project_id.map(ProjectId),
                project_name: row.project_name,
                agent: agent_ref(row.agent_id, row.agent_name),
                runs: row.runs,
                spent: spent(row.input_tokens, row.output_tokens, row.cost_micros),
            })
            .collect())
    }

    async fn agent_rows(
        &mut self,
        organization_id: OrganizationId,
        period: &Period,
        filter: &CostFilter,
    ) -> Result<Vec<AgentRow>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            WITH run_rows AS (
            SELECT a.id AS agent_id, COALESCE(a.name, s.agent, 'unknown') AS agent_name,
                   count(DISTINCT s.run_id) AS runs,
                   COALESCE(sum(s.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(s.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(s.cost_micros), 0)::bigint AS cost_micros
            FROM run_steps s
            JOIN runs r ON r.id = s.run_id AND r.organization_id = s.organization_id
            LEFT JOIN agent_tasks t ON t.run_id = s.run_id AND t.organization_id = s.organization_id
            LEFT JOIN agents a ON a.id = t.agent_id AND a.organization_id = s.organization_id
            WHERE s.organization_id = $1 AND s.started_at >= $2 AND s.started_at < $3
              AND ($4::uuid IS NULL OR a.id = $4) AND ($5::uuid IS NULL OR r.card_id = $5)
            GROUP BY a.id, COALESCE(a.name, s.agent, 'unknown')
            ),
            captain_rows AS (
            SELECT NULL::uuid AS agent_id, 'Captain'::text AS agent_name,
                   count(DISTINCT c.conversation_id) AS runs,
                   COALESCE(sum(c.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(c.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(c.cost_micros), 0)::bigint AS cost_micros
            FROM conversation_costs c
            WHERE c.organization_id = $1 AND c.created_at >= $2 AND c.created_at < $3
              AND $4::uuid IS NULL AND $5::uuid IS NULL
            HAVING count(*) > 0
            ),
            router_rows AS (
            SELECT NULL::uuid AS agent_id, 'Router'::text AS agent_name,
                   count(*) AS runs,
                   COALESCE(sum(g.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(g.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(g.cost_micros), 0)::bigint AS cost_micros
            FROM card_routings g
            WHERE g.organization_id = $1 AND g.created_at >= $2 AND g.created_at < $3
              AND g.router_model IS NOT NULL
              AND $4::uuid IS NULL AND ($5::uuid IS NULL OR g.card_id = $5)
            HAVING count(*) > 0
            )
            SELECT agent_id AS "agent_id?", agent_name AS "agent_name!",
                   runs AS "runs!", input_tokens AS "input_tokens!",
                   output_tokens AS "output_tokens!", cost_micros AS "cost_micros!"
            FROM (SELECT * FROM run_rows UNION ALL SELECT * FROM captain_rows
                  UNION ALL SELECT * FROM router_rows) u
            ORDER BY 6 DESC, 2, agent_id
            "#,
            organization_id.0,
            period.from(),
            period.to(),
            filter.agent.map(|id| id.0),
            filter.card.map(|id| id.0),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(rows
            .into_iter()
            .map(|row| AgentRow {
                agent: agent_ref(row.agent_id, row.agent_name),
                runs: row.runs,
                spent: spent(row.input_tokens, row.output_tokens, row.cost_micros),
            })
            .collect())
    }

    async fn task_rows(
        &mut self,
        organization_id: OrganizationId,
        period: &Period,
        project: Option<ProjectId>,
        filter: &CostFilter,
    ) -> Result<Vec<TaskAgentRow>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            SELECT c.id AS "card_id!", c.title AS "title!", c.project_id AS "project_id?",
                   a.id AS "agent_id?", COALESCE(a.name, s.agent, 'unknown') AS "agent_name!",
                   count(DISTINCT s.run_id) AS "runs!",
                   COALESCE(sum(s.input_tokens), 0)::bigint AS "input_tokens!",
                   COALESCE(sum(s.output_tokens), 0)::bigint AS "output_tokens!",
                   COALESCE(sum(s.cost_micros), 0)::bigint AS "cost_micros!"
            FROM run_steps s
            JOIN runs r ON r.id = s.run_id AND r.organization_id = s.organization_id
            LEFT JOIN agent_tasks t ON t.run_id = s.run_id AND t.organization_id = s.organization_id
            LEFT JOIN agents a ON a.id = t.agent_id AND a.organization_id = s.organization_id
            LEFT JOIN cards c ON c.id = r.card_id AND c.organization_id = s.organization_id
            WHERE s.organization_id = $1 AND s.started_at >= $2 AND s.started_at < $3
              AND r.card_id IS NOT NULL
              AND ($4::uuid IS NULL OR c.project_id = $4)
              AND ($5::uuid IS NULL OR a.id = $5) AND ($6::uuid IS NULL OR r.card_id = $6)
            GROUP BY c.id, c.title, c.project_id, a.id, COALESCE(a.name, s.agent, 'unknown')
            ORDER BY 9 DESC, c.title, c.id, 5, a.id
            "#,
            organization_id.0,
            period.from(),
            period.to(),
            project.map(|id| id.0),
            filter.agent.map(|id| id.0),
            filter.card.map(|id| id.0),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(rows
            .into_iter()
            .map(|row| TaskAgentRow {
                card_id: CardId(row.card_id),
                title: row.title,
                project_id: row.project_id.map(ProjectId),
                agent: agent_ref(row.agent_id, row.agent_name),
                runs: row.runs,
                spent: spent(row.input_tokens, row.output_tokens, row.cost_micros),
            })
            .collect())
    }

    async fn user_rows(
        &mut self,
        organization_id: OrganizationId,
        period: &Period,
        filter: &CostFilter,
    ) -> Result<Vec<UserModelRow>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            WITH run_rows AS (
            SELECT r.initiated_by AS "user", COALESCE(s.model, 'unknown') AS model,
                   COALESCE(sum(s.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(s.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(s.cost_micros), 0)::bigint AS cost_micros
            FROM run_steps s
            JOIN runs r ON r.id = s.run_id AND r.organization_id = s.organization_id
            LEFT JOIN agent_tasks t ON t.run_id = s.run_id AND t.organization_id = s.organization_id
            LEFT JOIN agents a ON a.id = t.agent_id AND a.organization_id = s.organization_id
            WHERE s.organization_id = $1 AND s.started_at >= $2 AND s.started_at < $3
              AND ($4::uuid IS NULL OR a.id = $4) AND ($5::uuid IS NULL OR r.card_id = $5)
            GROUP BY r.initiated_by, COALESCE(s.model, 'unknown')
            ),
            captain_rows AS (
            SELECT c.owner_subject AS "user", c.model AS model,
                   COALESCE(sum(c.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(c.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(c.cost_micros), 0)::bigint AS cost_micros
            FROM conversation_costs c
            WHERE c.organization_id = $1 AND c.created_at >= $2 AND c.created_at < $3
              AND $4::uuid IS NULL AND $5::uuid IS NULL
            GROUP BY c.owner_subject, c.model
            ),
            router_rows AS (
            SELECT g.routed_by AS "user", g.router_model AS model,
                   COALESCE(sum(g.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(g.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(g.cost_micros), 0)::bigint AS cost_micros
            FROM card_routings g
            WHERE g.organization_id = $1 AND g.created_at >= $2 AND g.created_at < $3
              AND g.router_model IS NOT NULL
              AND $4::uuid IS NULL AND ($5::uuid IS NULL OR g.card_id = $5)
            GROUP BY g.routed_by, g.router_model
            )
            SELECT "user" AS "user!", model AS "model!",
                   COALESCE(sum(input_tokens), 0)::bigint AS "input_tokens!",
                   COALESCE(sum(output_tokens), 0)::bigint AS "output_tokens!",
                   COALESCE(sum(cost_micros), 0)::bigint AS "cost_micros!"
            FROM (SELECT * FROM run_rows UNION ALL SELECT * FROM captain_rows
                  UNION ALL SELECT * FROM router_rows) u
            GROUP BY "user", model
            ORDER BY 5 DESC, 1, 2
            "#,
            organization_id.0,
            period.from(),
            period.to(),
            filter.agent.map(|id| id.0),
            filter.card.map(|id| id.0),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(rows
            .into_iter()
            .map(|row| UserModelRow {
                user: row.user,
                model: row.model,
                spent: spent(row.input_tokens, row.output_tokens, row.cost_micros),
            })
            .collect())
    }

    async fn day_rows(
        &mut self,
        organization_id: OrganizationId,
        period: &Period,
        filter: &CostFilter,
    ) -> Result<Vec<DaySpend>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            WITH run_rows AS (
            SELECT (s.started_at AT TIME ZONE 'UTC')::date AS day,
                   COALESCE(sum(s.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(s.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(s.cost_micros), 0)::bigint AS cost_micros
            FROM run_steps s
            JOIN runs r ON r.id = s.run_id AND r.organization_id = s.organization_id
            LEFT JOIN agent_tasks t ON t.run_id = s.run_id AND t.organization_id = s.organization_id
            LEFT JOIN agents a ON a.id = t.agent_id AND a.organization_id = s.organization_id
            WHERE s.organization_id = $1 AND s.started_at >= $2 AND s.started_at < $3
              AND ($4::uuid IS NULL OR a.id = $4) AND ($5::uuid IS NULL OR r.card_id = $5)
            GROUP BY 1
            ),
            captain_rows AS (
            SELECT (c.created_at AT TIME ZONE 'UTC')::date AS day,
                   COALESCE(sum(c.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(c.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(c.cost_micros), 0)::bigint AS cost_micros
            FROM conversation_costs c
            WHERE c.organization_id = $1 AND c.created_at >= $2 AND c.created_at < $3
              AND $4::uuid IS NULL AND $5::uuid IS NULL
            GROUP BY 1
            ),
            router_rows AS (
            SELECT (g.created_at AT TIME ZONE 'UTC')::date AS day,
                   COALESCE(sum(g.input_tokens), 0)::bigint AS input_tokens,
                   COALESCE(sum(g.output_tokens), 0)::bigint AS output_tokens,
                   COALESCE(sum(g.cost_micros), 0)::bigint AS cost_micros
            FROM card_routings g
            WHERE g.organization_id = $1 AND g.created_at >= $2 AND g.created_at < $3
              AND g.router_model IS NOT NULL
              AND $4::uuid IS NULL AND ($5::uuid IS NULL OR g.card_id = $5)
            GROUP BY 1
            )
            SELECT day AS "day!",
                   COALESCE(sum(input_tokens), 0)::bigint AS "input_tokens!",
                   COALESCE(sum(output_tokens), 0)::bigint AS "output_tokens!",
                   COALESCE(sum(cost_micros), 0)::bigint AS "cost_micros!"
            FROM (SELECT * FROM run_rows UNION ALL SELECT * FROM captain_rows
                  UNION ALL SELECT * FROM router_rows) u
            GROUP BY day
            ORDER BY day
            "#,
            organization_id.0,
            period.from(),
            period.to(),
            filter.agent.map(|id| id.0),
            filter.card.map(|id| id.0),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(rows
            .into_iter()
            .map(|row| DaySpend {
                day: row.day,
                spent: spent(row.input_tokens, row.output_tokens, row.cost_micros),
            })
            .collect())
    }

    async fn card_flow(
        &mut self,
        organization_id: OrganizationId,
        period: &Period,
    ) -> Result<CardFlow, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query!(
            r#"
            WITH moves AS (
                SELECT o.id, o.envelope->'payload'->>'card_id' AS card_id,
                       o.envelope->'payload'->>'from' AS from_column,
                       o.envelope->'payload'->>'to' AS to_column,
                       o.created_at
                FROM outbox_events o
                WHERE o.organization_id = $1 AND o.kind = 'card.moved'
            ),
            finished AS (
                SELECT card_id, min(created_at) AS finished_at
                FROM moves
                WHERE to_column = 'done' AND created_at >= $2 AND created_at < $3
                GROUP BY card_id
            ),
            proposals AS (
                SELECT o.envelope->'payload'->>'card_id' AS card_id, min(o.created_at) AS proposed_at
                FROM outbox_events o
                WHERE o.organization_id = $1 AND o.kind = 'card.proposed'
                  AND o.created_at >= $2 AND o.created_at < $3
                GROUP BY 1
            ),
            decisions AS (
                SELECT p.card_id, d.to_column,
                       extract(epoch FROM d.created_at - p.proposed_at)::float8 AS delay
                FROM proposals p
                JOIN LATERAL (
                    SELECT m.to_column, m.created_at FROM moves m
                    WHERE m.card_id = p.card_id AND m.from_column = 'proposed'
                      AND m.created_at >= p.proposed_at
                    ORDER BY m.created_at, m.id
                    LIMIT 1
                ) d ON d.created_at < $3
            )
            SELECT (SELECT count(*) FROM finished) AS "finished!",
                   (SELECT count(*) FROM finished f WHERE NOT EXISTS (
                        SELECT 1 FROM moves m
                        WHERE m.card_id = f.card_id AND m.from_column = 'done'
                          AND m.created_at < f.finished_at)) AS "finished_first_time!",
                   (SELECT count(*) FROM proposals) AS "proposed!",
                   (SELECT count(*) FROM decisions WHERE to_column = 'rejected') AS "rejected!",
                   (SELECT count(*) FROM decisions WHERE to_column <> 'rejected') AS "validated!",
                   (SELECT percentile_cont(0.5) WITHIN GROUP (ORDER BY delay) FROM decisions)
                       AS "median?"
            "#,
            organization_id.0,
            period.from(),
            period.to(),
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(CardFlow {
            finished: row.finished,
            finished_first_time: row.finished_first_time,
            proposed: row.proposed,
            proposed_validated: row.validated,
            proposed_rejected: row.rejected,
            decision_delay_median_seconds: row.median.map(|seconds| seconds.round() as i64),
        })
    }

    async fn project_exists(
        &mut self,
        organization_id: OrganizationId,
        project_id: ProjectId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM projects WHERE organization_id = $1 AND id = $2) AS "exists!""#,
            organization_id.0,
            project_id.0,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn agent_exists(
        &mut self,
        organization_id: OrganizationId,
        agent_id: AgentId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM agents WHERE organization_id = $1 AND id = $2) AS "exists!""#,
            organization_id.0,
            agent_id.0,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn card_exists(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"SELECT EXISTS (SELECT 1 FROM cards WHERE organization_id = $1 AND id = $2) AS "exists!""#,
            organization_id.0,
            card_id.0,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }
}
