use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_core::domain::organization::currency::OrganizationCurrency;
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath)]
#[typed_path("/api/v1/organization/currency")]
pub struct CurrencyPath;

#[derive(Debug, Serialize, ToSchema)]
pub struct CurrencyResponse {
    #[schema(example = "EUR")]
    pub currency: String,
    /// Units of the currency per 1 USD.
    pub usd_rate: f64,
    pub usd_rate_updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetCurrencyRequest {
    /// One of USD, EUR, GBP, CHF, CAD.
    pub currency: String,
    /// Units of the currency per 1 USD. Ignored for USD, which is always 1.
    pub usd_rate: f64,
}

fn respond(money: &OrganizationCurrency) -> Json<CurrencyResponse> {
    Json(CurrencyResponse {
        currency: money.currency.code().to_owned(),
        usd_rate: money.usd_rate,
        usd_rate_updated_at: money.updated_at,
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/organization/currency",
    operation_id = "getOrganizationCurrency",
    tag = super::TAG,
    responses(
        (status = 200, description = "The currency costs are displayed in", body = CurrencyResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn get_handler(
    _: CurrencyPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<CurrencyResponse>, ApiError> {
    let money = state
        .usecase
        .organization_currency(caller.organization.id)
        .await?;
    Ok(respond(&money))
}

#[utoipa::path(
    put,
    path = "/api/v1/organization/currency",
    operation_id = "setOrganizationCurrency",
    tag = super::TAG,
    request_body = SetCurrencyRequest,
    responses(
        (status = 200, description = "The new currency", body = CurrencyResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is not an administrator", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "Unknown currency or a rate that is not positive", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn put_handler(
    _: CurrencyPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<SetCurrencyRequest>,
) -> Result<Json<CurrencyResponse>, ApiError> {
    let money = state
        .usecase
        .set_organization_currency(caller.subject(), &request.currency, request.usd_rate)
        .await?;
    Ok(respond(&money))
}
