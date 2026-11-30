use axum::{Extension, extract::State, http::StatusCode};
use axum_extra::routing::TypedPath;
use matos_common::CardId;
use matos_handlers::{ApiError, AppState, Caller};
use serde::Deserialize;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}")]
pub struct DeleteCardPath {
    pub card_id: CardId,
}

#[utoipa::path(
    delete,
    path = "/api/v1/cards/{card_id}",
    operation_id = "deleteCard",
    tag = super::TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    responses(
        (status = 204, description = "The card, its comments, its runs and its attachments (rows and bytes) are deleted"),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The policy refused the deletion", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "A run is active on the card", body = matos_handlers::errors::ApiErrorResponse),
        (status = 500, description = "An attachment's bytes could not be deleted: the card is kept", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    DeleteCardPath { card_id }: DeleteCardPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<StatusCode, ApiError> {
    state.usecase.delete_card(caller.subject(), card_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
