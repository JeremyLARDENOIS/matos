mod tx;

use matos_common::CoreError;
use std::str::FromStr;

use sqlx::{
    PgPool,
    postgres::{PgConnectOptions, PgPoolOptions},
};

pub use tx::{SharedTx, with_tx, with_tx_emitting};

pub const AUTHORIZATION_MAX_CONNECTIONS: u32 = 4;

pub async fn connect(url: &str, max_connections: u32) -> Result<PgPool, CoreError> {
    let options = PgConnectOptions::from_str(url).map_err(map_sqlx_error)?;
    // Without this line a service waiting for an unreachable database says
    // nothing until the pool gives up.
    tracing::info!(
        host = options.get_host(),
        port = options.get_port(),
        database = options.get_database().unwrap_or_default(),
        "connecting to postgres"
    );
    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .connect_with(options)
        .await
        .map_err(map_sqlx_error)?;
    tracing::info!("connected to postgres");
    Ok(pool)
}

/// Connections kept apart for authorization. A decision is taken while the
/// business transaction already holds a connection: drawing the second one from
/// the same pool deadlocks as soon as concurrent transactions hold them all.
/// Opened on first use.
pub fn authorization_pool(pool: &PgPool) -> PgPool {
    pool.options()
        .clone()
        .min_connections(0)
        .max_connections(AUTHORIZATION_MAX_CONNECTIONS)
        .connect_lazy_with(pool.connect_options().as_ref().clone())
}

pub async fn ping(pool: &PgPool) -> Result<(), CoreError> {
    sqlx::query_scalar!(r#"SELECT 1 AS "one!""#)
        .fetch_one(pool)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
}

pub fn map_sqlx_error(error: sqlx::Error) -> CoreError {
    match error {
        sqlx::Error::RowNotFound => CoreError::NotFound,
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            CoreError::Conflict(db.message().to_owned())
        }
        other => CoreError::Database(other.to_string()),
    }
}
