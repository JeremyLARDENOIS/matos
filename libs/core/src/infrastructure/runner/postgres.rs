use chrono::{DateTime, Utc};
use matos_common::CoreError;
use matos_macros::repository;

use crate::{
    domain::runner::{HarnessInfo, Runner, RunnerId, ports::RunnerRepository},
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

struct RunnerRow {
    id: String,
    name: String,
    harnesses: serde_json::Value,
    labels: serde_json::Value,
    heartbeat_secs: i32,
    last_seen_at: DateTime<Utc>,
}

impl TryFrom<RunnerRow> for Runner {
    type Error = CoreError;

    fn try_from(row: RunnerRow) -> Result<Self, Self::Error> {
        let invalid = |what: &str, error: String| {
            CoreError::Internal(format!("runner {} has an invalid {what}: {error}", row.id))
        };
        Ok(Self {
            harnesses: serde_json::from_value::<Vec<HarnessInfo>>(row.harnesses.clone())
                .map_err(|error| invalid("harness list", error.to_string()))?,
            labels: serde_json::from_value::<Vec<String>>(row.labels.clone())
                .map_err(|error| invalid("label list", error.to_string()))?,
            heartbeat_secs: u32::try_from(row.heartbeat_secs)
                .map_err(|error| invalid("heartbeat", error.to_string()))?,
            last_seen_at: row.last_seen_at,
            name: row.name,
            id: RunnerId::try_from(row.id.clone())
                .map_err(|error| invalid("id", error.to_string()))?,
        })
    }
}

#[repository(domain = Runner, backend = Postgres)]
pub struct PgRunnerRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgRunnerRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl RunnerRepository for PgRunnerRepository<'_> {
    async fn upsert(&mut self, runner: &Runner) -> Result<(), CoreError> {
        let harnesses = serde_json::to_value(&runner.harnesses)
            .map_err(|error| CoreError::Internal(error.to_string()))?;
        let labels = serde_json::to_value(&runner.labels)
            .map_err(|error| CoreError::Internal(error.to_string()))?;
        let heartbeat_secs = i32::try_from(runner.heartbeat_secs)
            .map_err(|_| CoreError::Invalid("the heartbeat is too long".into()))?;
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO runners (id, name, harnesses, labels, heartbeat_secs, last_seen_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            ON CONFLICT (id) DO UPDATE
            SET name = EXCLUDED.name, harnesses = EXCLUDED.harnesses, labels = EXCLUDED.labels,
                heartbeat_secs = EXCLUDED.heartbeat_secs,
                last_seen_at = GREATEST(runners.last_seen_at, EXCLUDED.last_seen_at)
            "#,
            runner.id.as_str(),
            runner.name,
            harnesses,
            labels,
            heartbeat_secs,
            runner.last_seen_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn list(&mut self) -> Result<Vec<Runner>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            RunnerRow,
            r#"
            SELECT id, name, harnesses, labels, heartbeat_secs, last_seen_at
            FROM runners
            ORDER BY id
            "#
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Runner::try_from)
        .collect()
    }

    async fn find(&mut self, id: &RunnerId) -> Result<Option<Runner>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            RunnerRow,
            r#"
            SELECT id, name, harnesses, labels, heartbeat_secs, last_seen_at
            FROM runners
            WHERE id = $1
            "#,
            id.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Runner::try_from)
        .transpose()
    }
}
