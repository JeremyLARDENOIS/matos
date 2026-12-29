use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_common::RunId;
use matos_core::domain::run::checkpoint::{Checkpoint, CheckpointSummary};
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/runs/{run_id}/checkpoints")]
pub struct RunCheckpointsPath {
    pub run_id: RunId,
}

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/runs/{run_id}/checkpoints/{seq}")]
pub struct RunCheckpointPath {
    pub run_id: RunId,
    pub seq: i32,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CheckpointSummaryResponse {
    /// The step's number in the execution, from 1.
    pub seq: i32,
    /// What ended the step: a Claude Code tool name, or `codex` for a turn.
    pub tool: String,
    pub files: Vec<String>,
    pub insertions: i32,
    pub deletions: i32,
    /// The patch was too large to keep: only these statistics remain.
    pub truncated: bool,
    pub patch_bytes: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CheckpointListResponse {
    pub checkpoints: Vec<CheckpointSummaryResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CheckpointResponse {
    #[serde(flatten)]
    pub summary: CheckpointSummaryResponse,
    /// The step's unified diff against the previous step; empty when truncated.
    pub patch: String,
    pub sha256: String,
}

impl From<CheckpointSummary> for CheckpointSummaryResponse {
    fn from(summary: CheckpointSummary) -> Self {
        Self {
            seq: summary.seq,
            tool: summary.tool,
            files: summary.files,
            insertions: summary.insertions,
            deletions: summary.deletions,
            truncated: summary.truncated,
            patch_bytes: summary.patch_bytes,
            created_at: summary.created_at,
        }
    }
}

impl From<Checkpoint> for CheckpointResponse {
    fn from(checkpoint: Checkpoint) -> Self {
        Self {
            summary: checkpoint.summary.into(),
            patch: checkpoint.patch,
            sha256: checkpoint.sha256,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/runs/{run_id}/checkpoints",
    operation_id = "listRunCheckpoints",
    tag = super::TAG,
    params(("run_id" = RunId, Path, description = "Run identifier")),
    responses(
        (status = 200, description = "The write steps of an execution, in order, without their patch", body = CheckpointListResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such run in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn list_handler(
    RunCheckpointsPath { run_id }: RunCheckpointsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<CheckpointListResponse>, ApiError> {
    let checkpoints = state
        .usecase
        .list_run_checkpoints(caller.subject(), run_id)
        .await?;
    Ok(Json(CheckpointListResponse {
        checkpoints: checkpoints.into_iter().map(Into::into).collect(),
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/runs/{run_id}/checkpoints/{seq}",
    operation_id = "getRunCheckpoint",
    tag = super::TAG,
    params(
        ("run_id" = RunId, Path, description = "Run identifier"),
        ("seq" = i32, Path, description = "Step number, from 1"),
    ),
    responses(
        (status = 200, description = "One write step with its patch", body = CheckpointResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such run or step in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn get_handler(
    RunCheckpointPath { run_id, seq }: RunCheckpointPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<CheckpointResponse>, ApiError> {
    let checkpoint = state
        .usecase
        .get_run_checkpoint(caller.subject(), run_id, seq)
        .await?;
    Ok(Json(checkpoint.into()))
}
