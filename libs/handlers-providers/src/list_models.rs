use std::time::Instant;

use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_core::domain::provider::ports::ModelCatalog;
use matos_handlers::{ApiError, Caller};
use serde::Deserialize;

use crate::{dto::ModelCatalogResponse, state::ProvidersState};

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/models")]
pub struct ModelsPath;

#[utoipa::path(
    get,
    description = "The organization's providers and the caller's own. Cached for ten minutes per member, until those providers change.",
    path = "/api/v1/models",
    operation_id = "listModels",
    tag = super::TAG,
    responses(
        (status = 200, description = "What the configured providers offer; an unreachable provider is reported in `errors`", body = ModelCatalogResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller is an agent", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<C: ModelCatalog + 'static>(
    _: ModelsPath,
    State(state): State<ProvidersState<C>>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<ModelCatalogResponse>, ApiError> {
    let viewer = (caller.organization.id, caller.subject().id);
    let now = Instant::now();
    let listing = match state.cache.get(&viewer, now) {
        Some(cached) => {
            state.usecase.list_providers(caller.subject()).await?;
            cached
        }
        None => {
            let listing = state
                .usecase
                .list_models(caller.subject(), state.catalog.as_ref())
                .await?;
            state.cache.put(viewer, listing.clone(), now);
            listing
        }
    };
    let prices = state.usecase.model_prices(caller.subject()).await?;
    Ok(Json(listing.priced_with(&prices).into()))
}
