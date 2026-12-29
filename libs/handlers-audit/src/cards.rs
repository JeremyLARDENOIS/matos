use axum::{
    Extension, Json,
    extract::{Query, State},
};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_core::domain::cost::CardFlow;
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use crate::costs::period;

#[derive(TypedPath)]
#[typed_path("/api/v1/analytics/cards")]
pub struct CardFlowPath;

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CardFlowQuery {
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CardFlowResponse {
    pub finished: i64,
    pub finished_first_time: i64,
    pub proposed: i64,
    pub proposed_validated: i64,
    pub proposed_rejected: i64,
    pub decision_delay_median_seconds: Option<i64>,
}

impl From<CardFlow> for CardFlowResponse {
    fn from(flow: CardFlow) -> Self {
        Self {
            finished: flow.finished,
            finished_first_time: flow.finished_first_time,
            proposed: flow.proposed,
            proposed_validated: flow.proposed_validated,
            proposed_rejected: flow.proposed_rejected,
            decision_delay_median_seconds: flow.decision_delay_median_seconds,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/analytics/cards",
    operation_id = "getCardFlow",
    tag = super::TAG,
    params(CardFlowQuery),
    responses(
        (status = 200, description = "Cards finished and proposed over the window, with how they were decided and the median decision delay", body = CardFlowResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the read; agents have no access to analytics", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "`from` is not before `to`", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    _: CardFlowPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Query(query): Query<CardFlowQuery>,
) -> Result<Json<CardFlowResponse>, ApiError> {
    let period = period(query.from, query.to)?;
    let flow = state.usecase.card_flow(caller.subject(), period).await?;
    Ok(Json(flow.into()))
}
