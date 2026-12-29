use chrono::{DateTime, Utc};
use matos_common::{AgentId, CoreError, OrganizationId};
use matos_macros::repository;
use uuid::Uuid;

use crate::{
    domain::agent_memory::{AgentMemory, AgentMemoryRecord, ports::AgentMemoryRepository},
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

#[repository(domain = AgentMemory, backend = Postgres)]
pub struct PgAgentMemoryRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgAgentMemoryRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

struct MemoryRow {
    agent_id: Uuid,
    organization_id: Uuid,
    content: String,
    updated_by: String,
    updated_at: DateTime<Utc>,
}

impl TryFrom<MemoryRow> for AgentMemoryRecord {
    type Error = CoreError;

    fn try_from(row: MemoryRow) -> Result<Self, Self::Error> {
        Ok(Self {
            agent_id: AgentId(row.agent_id),
            organization_id: OrganizationId(row.organization_id),
            content: AgentMemory::try_from(row.content)?,
            updated_by: row.updated_by,
            updated_at: row.updated_at,
        })
    }
}

impl AgentMemoryRepository for PgAgentMemoryRepository<'_> {
    async fn find(
        &mut self,
        organization_id: OrganizationId,
        agent_id: AgentId,
    ) -> Result<Option<AgentMemoryRecord>, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query_as!(
            MemoryRow,
            r#"
            SELECT agent_id, organization_id, content, updated_by, updated_at
            FROM agent_memories
            WHERE organization_id = $1 AND agent_id = $2
            "#,
            organization_id.0,
            agent_id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        row.map(AgentMemoryRecord::try_from).transpose()
    }

    async fn find_for_update(
        &mut self,
        organization_id: OrganizationId,
        agent_id: AgentId,
    ) -> Result<Option<AgentMemoryRecord>, CoreError> {
        {
            let mut tx = self.tx.lock().await;
            sqlx::query!(
                r#"
                SELECT id FROM agents
                WHERE organization_id = $1 AND id = $2
                FOR NO KEY UPDATE
                "#,
                organization_id.0,
                agent_id.0,
            )
            .fetch_optional(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?
            .ok_or(CoreError::NotFound)?;
        }
        self.find(organization_id, agent_id).await
    }

    async fn upsert(&mut self, memory: &AgentMemoryRecord) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO agent_memories (agent_id, organization_id, content, updated_by, updated_at)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (agent_id) DO UPDATE
            SET content = EXCLUDED.content,
                updated_by = EXCLUDED.updated_by,
                updated_at = EXCLUDED.updated_at
            WHERE agent_memories.organization_id = EXCLUDED.organization_id
            "#,
            memory.agent_id.0,
            memory.organization_id.0,
            memory.content.as_str(),
            memory.updated_by,
            memory.updated_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }
}
