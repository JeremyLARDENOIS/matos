use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_handlers::{ApiError, Caller};
use serde::Deserialize;

use crate::{
    dto::{ModelPriceResponse, UpdateModelPriceRequest},
    state::ProvidersState,
};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/models/price")]
pub struct ModelPricePath;

#[utoipa::path(
    patch,
    description = "The price replaces the provider's and the built-in one for this organization: the next estimate of a call to the model uses it.",
    path = "/api/v1/models/price",
    operation_id = "updateModelPrice",
    tag = super::TAG,
    request_body = UpdateModelPriceRequest,
    responses(
        (status = 200, description = "The price now in force for the model", body = ModelPriceResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is not an organization admin", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "An empty model id or a price out of bounds", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: Send + Sync + 'static>(
    _: ModelPricePath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<UpdateModelPriceRequest>,
) -> Result<Json<ModelPriceResponse>, ApiError> {
    let price = state
        .usecase
        .set_model_price(
            caller.subject(),
            request.provider.into(),
            request.model,
            request.input_per_mtok_micros,
            request.output_per_mtok_micros,
        )
        .await?;
    Ok(Json(price.into()))
}
