use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_core::domain::runner::{HarnessInfo, Runner, harness_name};
use matos_handlers::{ApiError, AppState, Caller};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(TypedPath)]
#[typed_path("/api/v1/runners")]
pub struct RunnersPath;

#[derive(Debug, Serialize, ToSchema)]
pub struct RunnerListResponse {
    /// Every runner that ever announced itself, by id.
    pub items: Vec<RunnerResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RunnerResponse {
    /// The runner's `RUNNER_ID`, which an agent's `runner_id` setting names.
    pub id: String,
    pub name: String,
    pub labels: Vec<String>,
    /// The CLIs installed on the runner's machine.
    pub harnesses: Vec<RunnerHarnessResponse>,
    /// Seconds between two announcements.
    pub heartbeat_secs: u32,
    pub last_seen_at: DateTime<Utc>,
    /// Announced within its last three heartbeats: it can take a turn.
    pub online: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RunnerHarnessResponse {
    /// `claude` or `codex`.
    pub cli: String,
    /// As the CLI reports it; absent when it could not be read.
    pub version: Option<String>,
    /// Absent when the CLI offers no way to tell.
    pub signed_in: Option<bool>,
}

impl RunnerResponse {
    pub fn of(runner: Runner, now: DateTime<Utc>) -> Self {
        Self {
            online: runner.is_online(now),
            id: runner.id.as_str().to_owned(),
            name: runner.name,
            labels: runner.labels,
            harnesses: runner.harnesses.into_iter().map(Into::into).collect(),
            heartbeat_secs: runner.heartbeat_secs,
            last_seen_at: runner.last_seen_at,
        }
    }
}

impl From<HarnessInfo> for RunnerHarnessResponse {
    fn from(info: HarnessInfo) -> Self {
        Self {
            cli: harness_name(info.harness).to_owned(),
            version: info.version,
            signed_in: info.signed_in,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/runners",
    operation_id = "listRunners",
    tag = super::RUNNERS_TAG,
    responses(
        (status = 200, description = "The runners, by id, online or not", body = RunnerListResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller may not read the agents", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    _: RunnersPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<RunnerListResponse>, ApiError> {
    let runners = state.usecase.list_runners(caller.subject()).await?;
    let now = Utc::now();
    Ok(Json(RunnerListResponse {
        items: runners
            .into_iter()
            .map(|runner| RunnerResponse::of(runner, now))
            .collect(),
    }))
}
