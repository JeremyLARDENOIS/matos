use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId, RunId};
use matos_macros::repository;

use crate::{
    domain::run::{
        checkpoint::{Checkpoint, CheckpointSummary, NewCheckpoint},
        ports::CheckpointRepository,
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

struct SummaryRow {
    seq: i32,
    tool: String,
    files: Vec<String>,
    insertions: i32,
    deletions: i32,
    truncated: bool,
    patch_bytes: i64,
    created_at: DateTime<Utc>,
}

impl From<SummaryRow> for CheckpointSummary {
    fn from(row: SummaryRow) -> Self {
        Self {
            seq: row.seq,
            tool: row.tool,
            files: row.files,
            insertions: row.insertions,
            deletions: row.deletions,
            truncated: row.truncated,
            patch_bytes: row.patch_bytes,
            created_at: row.created_at,
        }
    }
}

#[repository(domain = Checkpoint, backend = Postgres)]
pub struct PgCheckpointRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgCheckpointRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl CheckpointRepository for PgCheckpointRepository<'_> {
    async fn store(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        checkpoints: &[NewCheckpoint],
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        for checkpoint in checkpoints {
            sqlx::query!(
                r#"
                INSERT INTO execution_checkpoints
                    (run_id, seq, tool, files, insertions, deletions, patch, truncated, sha256)
                SELECT r.id, $3, $4, $5, $6, $7, $8, $9, $10
                FROM runs r
                WHERE r.id = $2 AND r.organization_id = $1
                ON CONFLICT (run_id, seq) DO NOTHING
                "#,
                organization_id.0,
                run_id.0,
                checkpoint.seq,
                checkpoint.tool,
                &checkpoint.files,
                checkpoint.insertions,
                checkpoint.deletions,
                checkpoint.patch,
                checkpoint.truncated,
                checkpoint.sha256,
            )
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        }
        Ok(())
    }

    async fn list(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
    ) -> Result<Vec<CheckpointSummary>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query_as!(
            SummaryRow,
            r#"
            SELECT c.seq, c.tool, c.files, c.insertions, c.deletions, c.truncated,
                   octet_length(c.patch)::bigint AS "patch_bytes!", c.created_at
            FROM execution_checkpoints c
            JOIN runs r ON r.id = c.run_id
            WHERE r.organization_id = $1 AND c.run_id = $2
            ORDER BY c.seq
            "#,
            organization_id.0,
            run_id.0,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(rows.into_iter().map(CheckpointSummary::from).collect())
    }

    async fn find(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        seq: i32,
    ) -> Result<Option<Checkpoint>, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query!(
            r#"
            SELECT c.seq, c.tool, c.files, c.insertions, c.deletions, c.truncated,
                   octet_length(c.patch)::bigint AS "patch_bytes!", c.created_at,
                   c.patch, c.sha256
            FROM execution_checkpoints c
            JOIN runs r ON r.id = c.run_id
            WHERE r.organization_id = $1 AND c.run_id = $2 AND c.seq = $3
            "#,
            organization_id.0,
            run_id.0,
            seq,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(row.map(|row| Checkpoint {
            summary: CheckpointSummary {
                seq: row.seq,
                tool: row.tool,
                files: row.files,
                insertions: row.insertions,
                deletions: row.deletions,
                truncated: row.truncated,
                patch_bytes: row.patch_bytes,
                created_at: row.created_at,
            },
            patch: row.patch,
            sha256: row.sha256,
        }))
    }
}
