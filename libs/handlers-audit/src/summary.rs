use axum::{
    Extension, Json,
    extract::{Query, State},
};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_common::CoreError;
use matos_core::domain::{
    audit::{AuditSummary, SUMMARY_WINDOW_DAYS},
    cost::Period,
};
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(TypedPath)]
#[typed_path("/api/v1/audit/summary")]
pub struct SummaryPath;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SummaryQuery {
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema)]
#[schema(as = AuditSummaryResponse)]
pub struct SummaryResponse {
    pub approvals_decided: i64,
    pub approvals_rejected: i64,
    pub approvals_pending_created: i64,
    pub runs_total: i64,
    pub runs_read_only: i64,
}

impl From<AuditSummary> for SummaryResponse {
    fn from(summary: AuditSummary) -> Self {
        Self {
            approvals_decided: summary.approvals_decided,
            approvals_rejected: summary.approvals_rejected,
            approvals_pending_created: summary.approvals_pending_created,
            runs_total: summary.runs_total,
            runs_read_only: summary.runs_read_only,
        }
    }
}

fn period(from: Option<DateTime<Utc>>, to: Option<DateTime<Utc>>) -> Result<Period, CoreError> {
    Period::defaulting_to_days(from, to, Utc::now(), SUMMARY_WINDOW_DAYS)
}

#[utoipa::path(
    get,
    path = "/api/v1/audit/summary",
    operation_id = "getAuditSummary",
    tag = super::TAG,
    params(SummaryQuery),
    responses(
        (status = 200, description = "Approval decisions and read-only runs over the window; `from` is inclusive and `to` exclusive, the last 14 days by default", body = SummaryResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the read; agents have no access to the audit log", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "`from` is not before `to`", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    _: SummaryPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Query(query): Query<SummaryQuery>,
) -> Result<Json<SummaryResponse>, ApiError> {
    let period = period(query.from, query.to)?;
    let summary = state
        .usecase
        .audit_summary(caller.subject(), period)
        .await?;
    Ok(Json(summary.into()))
}
