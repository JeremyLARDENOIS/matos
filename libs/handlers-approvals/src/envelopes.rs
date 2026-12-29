use axum::{
    Extension, Json,
    extract::{Query, State},
    http::StatusCode,
};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Duration, SubsecRound, Utc};
use matos_common::{AgentId, ApprovalEnvelopeId, CoreError};
use matos_core::domain::approval::{
    envelope::{ApprovalEnvelope, EnvelopeStatus, ToolPattern, envelope_max_duration},
    service::NewEnvelope,
};
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(TypedPath)]
#[typed_path("/api/v1/approval-envelopes")]
pub struct EnvelopesPath;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/approval-envelopes/{envelope_id}")]
pub struct EnvelopePath {
    pub envelope_id: ApprovalEnvelopeId,
}

#[derive(Debug, Clone, Copy, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EnvelopeStatusDto {
    Active,
    Exhausted,
    Expired,
    Revoked,
}

impl From<EnvelopeStatus> for EnvelopeStatusDto {
    fn from(status: EnvelopeStatus) -> Self {
        match status {
            EnvelopeStatus::Active => Self::Active,
            EnvelopeStatus::Exhausted => Self::Exhausted,
            EnvelopeStatus::Expired => Self::Expired,
            EnvelopeStatus::Revoked => Self::Revoked,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EnvelopeResponse {
    pub id: ApprovalEnvelopeId,
    pub agent_id: AgentId,
    /// FerrisKey subject of the member whose runs it covers.
    pub member_id: String,
    /// Exact tool names, or a prefix ending with `*`.
    pub tools: Vec<String>,
    pub max_calls: i32,
    pub used_calls: i32,
    pub status: EnvelopeStatusDto,
    pub expires_at: DateTime<Utc>,
    pub created_by: String,
    pub created_at: DateTime<Utc>,
    pub revoked_at: Option<DateTime<Utc>>,
    pub revoked_by: Option<String>,
}

impl EnvelopeResponse {
    fn of(envelope: ApprovalEnvelope, now: DateTime<Utc>) -> Self {
        Self {
            status: envelope.status(now).into(),
            id: envelope.id,
            agent_id: envelope.agent_id,
            member_id: envelope.member,
            tools: envelope
                .tools
                .iter()
                .map(|tool| tool.as_str().to_owned())
                .collect(),
            max_calls: envelope.limits.max_calls(),
            used_calls: envelope.used_calls,
            expires_at: envelope.limits.expires_at(),
            created_by: envelope.created_by,
            created_at: envelope.created_at,
            revoked_at: envelope.revoked_at,
            revoked_by: envelope.revoked_by,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct EnvelopeListResponse {
    /// Newest first (the latest 200).
    pub items: Vec<EnvelopeResponse>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListEnvelopesQuery {
    /// Also lists the revoked, expired and spent ones; false by default.
    #[serde(default)]
    pub include_inactive: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateEnvelopeRequest {
    pub agent_id: AgentId,
    /// 1 to 20 exact tool names, or prefixes ending with `*` (never a bare `*`).
    pub tools: Vec<String>,
    /// 1 to 100.
    pub max_calls: i32,
    /// From 1 to 1440 (24 hours).
    pub expires_in_minutes: i64,
    /// The member whose runs it covers; the caller by default. Only an admin
    /// names another member.
    pub member_id: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/approval-envelopes",
    operation_id = "listApprovalEnvelopes",
    tag = super::TAG,
    params(ListEnvelopesQuery),
    responses(
        (status = 200, description = "The organization's pre-approvals, newest first; by default the ones that can still cover a call", body = EnvelopeListResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the read; agents have no access to pre-approvals", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn list_handler(
    _: EnvelopesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Query(query): Query<ListEnvelopesQuery>,
) -> Result<Json<EnvelopeListResponse>, ApiError> {
    let envelopes = state
        .usecase
        .list_approval_envelopes(caller.subject(), query.include_inactive)
        .await?;
    let now = Utc::now();
    Ok(Json(EnvelopeListResponse {
        items: envelopes
            .into_iter()
            .map(|envelope| EnvelopeResponse::of(envelope, now))
            .collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/approval-envelopes",
    operation_id = "createApprovalEnvelope",
    tag = super::TAG,
    request_body = CreateEnvelopeRequest,
    responses(
        (status = 201, description = "The pre-approval: the next `max_calls` calls of the agent to these tools, in runs the member starts, pass without an approval until `expires_at`; each leaves an approved approval decided by `envelope:<id>`", body = EnvelopeResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "A member pre-approves only for their own runs, an admin for anyone's; the refusal is audited", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such agent in the organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "No tools or more than 20, an invalid tool, max_calls outside 1 to 100, or a duration outside 1 minute to 24 hours", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn create_handler(
    _: EnvelopesPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<CreateEnvelopeRequest>,
) -> Result<(StatusCode, Json<EnvelopeResponse>), ApiError> {
    let now = Utc::now().trunc_subsecs(6);
    let minutes = request.expires_in_minutes;
    if minutes < 1 || Duration::minutes(minutes) > envelope_max_duration() {
        return Err(CoreError::Invalid("expires_in_minutes is between 1 and 1440".into()).into());
    }
    let tools = request
        .tools
        .into_iter()
        .map(ToolPattern::try_from)
        .collect::<Result<Vec<_>, _>>()?;
    let envelope = state
        .usecase
        .create_approval_envelope(
            caller.subject(),
            NewEnvelope {
                agent_id: request.agent_id,
                member: request.member_id,
                tools,
                max_calls: request.max_calls,
                expires_at: now + Duration::minutes(minutes),
            },
        )
        .await?;
    Ok((
        StatusCode::CREATED,
        Json(EnvelopeResponse::of(envelope, Utc::now())),
    ))
}

#[utoipa::path(
    delete,
    path = "/api/v1/approval-envelopes/{envelope_id}",
    operation_id = "revokeApprovalEnvelope",
    tag = super::TAG,
    params(("envelope_id" = ApprovalEnvelopeId, Path, description = "Pre-approval identifier")),
    responses(
        (status = 204, description = "The pre-approval covers nothing from now on (revoking twice is fine); the approvals it already stood for are kept"),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "A member revokes their own pre-approvals, an admin any; the refusal is audited", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such pre-approval in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn revoke_handler(
    EnvelopePath { envelope_id }: EnvelopePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    state
        .usecase
        .revoke_approval_envelope(caller.subject(), envelope_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
