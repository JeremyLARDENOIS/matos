use chrono::{DateTime, Utc};
use matos_common::{AgentId, CardId, CoreError, OrganizationId};
use matos_macros::repository;
use uuid::Uuid;

use crate::{
    domain::routing::{
        CardRouting, FallbackCause, RoutingChange, RoutingDecision, ports::CardRoutingRepository,
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

#[repository(domain = CardRouting, backend = Postgres)]
pub struct PgCardRoutingRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgCardRoutingRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

struct RoutingRow {
    id: Uuid,
    organization_id: Uuid,
    card_id: Option<Uuid>,
    routed_by: String,
    agent_id: Uuid,
    reason: Option<String>,
    fallback: Option<String>,
    router_model: Option<String>,
    input_tokens: i64,
    output_tokens: i64,
    cost_micros: i64,
    changed_agent_id: Option<Uuid>,
    changed_by: Option<String>,
    changed_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

impl TryFrom<RoutingRow> for CardRouting {
    type Error = CoreError;

    fn try_from(row: RoutingRow) -> Result<Self, Self::Error> {
        let decision = match (row.reason, row.fallback.as_deref()) {
            (_, Some(cause)) => RoutingDecision::Fallback(FallbackCause::try_from(cause)?),
            (Some(reason), None) => RoutingDecision::Routed { reason },
            (None, None) => {
                return Err(CoreError::Internal(
                    "a routing has neither a reason nor a fallback".into(),
                ));
            }
        };
        let change = match (row.changed_agent_id, row.changed_by, row.changed_at) {
            (Some(agent_id), Some(changed_by), Some(changed_at)) => Some(RoutingChange {
                agent_id: AgentId(agent_id),
                changed_by,
                changed_at,
            }),
            _ => None,
        };
        let card_id = row
            .card_id
            .map(CardId)
            .ok_or_else(|| CoreError::Internal("the routed card is gone".into()))?;
        Ok(Self {
            id: row.id,
            organization_id: OrganizationId(row.organization_id),
            card_id,
            routed_by: row.routed_by,
            agent_id: AgentId(row.agent_id),
            decision,
            router_model: row.router_model,
            input_tokens: row.input_tokens,
            output_tokens: row.output_tokens,
            cost_micros: row.cost_micros,
            change,
            created_at: row.created_at,
        })
    }
}

impl CardRoutingRepository for PgCardRoutingRepository<'_> {
    async fn record(&mut self, routing: &CardRouting) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO card_routings (
                id, organization_id, card_id, routed_by, agent_id, reason, fallback,
                router_model, input_tokens, output_tokens, cost_micros, created_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)
            "#,
            routing.id,
            routing.organization_id.0,
            routing.card_id.0,
            routing.routed_by,
            routing.agent_id.0,
            routing.reason(),
            routing.fallback().map(FallbackCause::as_str),
            routing.router_model,
            routing.input_tokens,
            routing.output_tokens,
            routing.cost_micros,
            routing.created_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn get(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<Option<CardRouting>, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query_as!(
            RoutingRow,
            r#"
            SELECT id, organization_id, card_id, routed_by, agent_id, reason, fallback,
                   router_model, input_tokens, output_tokens, cost_micros,
                   changed_agent_id, changed_by, changed_at, created_at
            FROM card_routings
            WHERE organization_id = $1 AND card_id = $2
            "#,
            organization_id.0,
            card_id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        row.map(CardRouting::try_from).transpose()
    }

    async fn record_change(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        change: &RoutingChange,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let updated = sqlx::query!(
            r#"
            UPDATE card_routings
            SET changed_agent_id = $3, changed_by = $4, changed_at = $5
            WHERE organization_id = $1 AND card_id = $2
            "#,
            organization_id.0,
            card_id.0,
            change.agent_id.0,
            change.changed_by,
            change.changed_at,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        match updated.rows_affected() {
            0 => Err(CoreError::NotFound),
            _ => Ok(()),
        }
    }
}
