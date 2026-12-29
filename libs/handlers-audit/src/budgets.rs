use axum::{Extension, Json, extract::State, http::StatusCode};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_common::{AgentId, CoreError};
use matos_core::domain::budget::{
    BudgetOverride, BudgetOverview, BudgetSettings, BudgetStatus, Limit,
};
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(TypedPath)]
#[typed_path("/api/v1/budgets")]
pub struct BudgetsPath;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/budgets/{budget_id}/overrides")]
pub struct BudgetOverridesPath {
    pub budget_id: Uuid,
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum BudgetScopeDto {
    Organization,
    Agent,
    Member,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BudgetResponse {
    pub id: Uuid,
    pub scope: BudgetScopeDto,
    /// Null for the organization's budget.
    pub agent_id: Option<AgentId>,
    pub agent_name: Option<String>,
    pub member_subject: Option<String>,
    pub member_name: Option<String>,
    /// In US cents.
    pub monthly_limit_cents: i64,
    /// What the active overrides add to the limit until the end of the month, in cents.
    pub override_cents: i64,
    pub alert_threshold_percent: i16,
    /// Spent this month, in micro-dollars, running calls' reservations included.
    pub spent_micros: i64,
    /// Share of the limit spent, rounded down; above 100 once exceeded.
    pub percent: i64,
    /// The spend reached the alert threshold.
    pub alert: bool,
    pub exceeded: bool,
    pub updated_by: String,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BudgetsResponse {
    /// The current month (UTC), `[month_start, month_end)`.
    pub month_start: DateTime<Utc>,
    pub month_end: DateTime<Utc>,
    /// Spent by the organization this month, budgeted or not, in micro-dollars.
    pub spent_micros: i64,
    /// The organization's budget first, then the agents' by name.
    pub items: Vec<BudgetResponse>,
    /// What running calls hold back this month, already counted in `spent_micros`, in micro-dollars.
    pub reserved_micros: i64,
    /// The overrides that still raise a limit, newest first.
    pub overrides: Vec<BudgetOverrideResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BudgetOverrideResponse {
    pub id: Uuid,
    pub budget_id: Uuid,
    /// In US cents, added to the limit until `expires_at`.
    pub extra_cents: i64,
    pub reason: String,
    pub granted_by: String,
    pub created_at: DateTime<Utc>,
    /// The end of the month the override was granted in.
    pub expires_at: DateTime<Utc>,
}

impl From<BudgetOverride> for BudgetOverrideResponse {
    fn from(grant: BudgetOverride) -> Self {
        Self {
            id: grant.id,
            budget_id: grant.budget_id,
            extra_cents: grant.extra_cents,
            reason: grant.reason,
            granted_by: grant.granted_by,
            created_at: grant.created_at,
            expires_at: grant.expires_at,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct GrantOverrideRequest {
    /// In US cents, 1 to 100 000 000 000.
    pub extra_cents: i64,
    /// Why the limit is raised, 1 to 500 characters.
    pub reason: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GrantOverrideResponse {
    #[serde(flatten)]
    pub grant: BudgetOverrideResponse,
    /// The paused runs the override let go on.
    pub resumed_run_ids: Vec<Uuid>,
}

impl From<BudgetStatus> for BudgetResponse {
    fn from(status: BudgetStatus) -> Self {
        let budget = status.budget;
        Self {
            id: budget.id,
            scope: match (budget.agent_id, &budget.member_subject) {
                (Some(_), _) => BudgetScopeDto::Agent,
                (None, Some(_)) => BudgetScopeDto::Member,
                (None, None) => BudgetScopeDto::Organization,
            },
            agent_id: budget.agent_id,
            agent_name: budget.agent_name,
            member_subject: budget.member_subject,
            member_name: budget.member_name,
            monthly_limit_cents: budget.limit.monthly_limit_cents,
            override_cents: budget.override_cents,
            alert_threshold_percent: budget.limit.alert_threshold_percent,
            spent_micros: status.spent_micros,
            percent: status.percent,
            alert: status.alert,
            exceeded: status.exceeded,
            updated_by: budget.updated_by,
            updated_at: budget.updated_at,
        }
    }
}

impl From<BudgetOverview> for BudgetsResponse {
    fn from(overview: BudgetOverview) -> Self {
        Self {
            month_start: overview.month_start,
            month_end: overview.month_end,
            spent_micros: overview.spent_micros,
            items: overview.items.into_iter().map(Into::into).collect(),
            reserved_micros: overview.reserved_micros,
            overrides: overview.overrides.into_iter().map(Into::into).collect(),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct LimitRequest {
    /// In US cents, 1 to 100 000 000 000.
    pub monthly_limit_cents: i64,
    /// 1 to 100, 80 by default.
    pub alert_threshold_percent: Option<i16>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AgentLimitRequest {
    pub agent_id: AgentId,
    pub monthly_limit_cents: i64,
    pub alert_threshold_percent: Option<i16>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct MemberLimitRequest {
    pub member_subject: String,
    pub monthly_limit_cents: i64,
    pub alert_threshold_percent: Option<i16>,
}

/// Every budget of the organization: what is left out is removed.
#[derive(Debug, Deserialize, ToSchema)]
pub struct SaveBudgetsRequest {
    /// Null removes the organization's budget.
    pub organization: Option<LimitRequest>,
    /// At most 200, one per agent.
    #[serde(default)]
    pub agents: Vec<AgentLimitRequest>,
    #[serde(default)]
    pub members: Vec<MemberLimitRequest>,
}

impl TryFrom<SaveBudgetsRequest> for BudgetSettings {
    type Error = CoreError;

    fn try_from(request: SaveBudgetsRequest) -> Result<Self, Self::Error> {
        let organization = request
            .organization
            .map(|limit| Limit::new(limit.monthly_limit_cents, limit.alert_threshold_percent))
            .transpose()?;
        let agents = request
            .agents
            .into_iter()
            .map(|agent| {
                Limit::new(agent.monthly_limit_cents, agent.alert_threshold_percent)
                    .map(|limit| (agent.agent_id, limit))
            })
            .collect::<Result<_, _>>()?;
        let members = request
            .members
            .into_iter()
            .map(|member| {
                Limit::new(member.monthly_limit_cents, member.alert_threshold_percent)
                    .map(|limit| (member.member_subject, limit))
            })
            .collect::<Result<_, _>>()?;
        BudgetSettings::new(organization, agents)?.with_members(members)
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/budgets",
    operation_id = "listBudgets",
    tag = super::TAG,
    responses(
        (status = 200, description = "The organization's monthly budgets and what was spent against them this month", body = BudgetsResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the read; agents have no access to budgets", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn get_handler(
    _: BudgetsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<BudgetsResponse>, ApiError> {
    let overview = state.usecase.budgets(caller.subject()).await?;
    Ok(Json(overview.into()))
}

#[utoipa::path(
    put,
    path = "/api/v1/budgets",
    operation_id = "saveBudgets",
    tag = super::TAG,
    request_body = SaveBudgetsRequest,
    responses(
        (status = 200, description = "The saved budgets, with this month's spend", body = BudgetsResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "Only an organization admin manages budgets; agents never do", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "A limit out of bounds, an agent or a member named twice or not in the organization", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn put_handler(
    _: BudgetsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<SaveBudgetsRequest>,
) -> Result<Json<BudgetsResponse>, ApiError> {
    let settings = BudgetSettings::try_from(request)?;
    let overview = state
        .usecase
        .save_budgets(caller.subject(), settings)
        .await?;
    Ok(Json(overview.into()))
}

#[utoipa::path(
    post,
    path = "/api/v1/budgets/{budget_id}/overrides",
    operation_id = "grantBudgetOverride",
    tag = super::TAG,
    params(("budget_id" = Uuid, Path, description = "The budget to raise")),
    request_body = GrantOverrideRequest,
    responses(
        (status = 201, description = "The override, and the paused runs it let go on", body = GrantOverrideResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "Only an organization admin grants an override; the refusal is audited", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such budget in the organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "An amount out of bounds or a missing reason", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn override_handler(
    path: BudgetOverridesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<GrantOverrideRequest>,
) -> Result<(StatusCode, Json<GrantOverrideResponse>), ApiError> {
    let granted = state
        .usecase
        .grant_budget_override(
            caller.subject(),
            path.budget_id,
            request.extra_cents,
            request.reason,
        )
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(GrantOverrideResponse {
            grant: granted.grant.into(),
            resumed_run_ids: granted.resumed.into_iter().map(|run| run.0).collect(),
        }),
    ))
}
