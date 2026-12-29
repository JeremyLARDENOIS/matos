use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_common::CardId;
use matos_handlers::{ApiError, AppState, Caller};
use serde::Deserialize;

use crate::response::CardDetailResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}")]
pub struct GetCardPath {
    pub card_id: CardId,
}

#[utoipa::path(
    get,
    path = "/api/v1/cards/{card_id}",
    operation_id = "getCard",
    tag = super::TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    responses(
        (status = 200, description = "The card with its comments, its runs and, when it was sent with `auto`, how it found its agent", body = CardDetailResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    GetCardPath { card_id }: GetCardPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<CardDetailResponse>, ApiError> {
    let detail = state.usecase.card_detail(caller.subject(), card_id).await?;
    let attachments = state
        .usecase
        .card_attachments(caller.subject(), card_id)
        .await?;
    let routing = state
        .usecase
        .card_routing(caller.subject(), card_id)
        .await?;
    Ok(Json(
        CardDetailResponse::new(detail, &attachments).with_routing(routing.as_ref()),
    ))
}
