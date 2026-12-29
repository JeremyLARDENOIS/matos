use axum::{Extension, Json, extract::State, http::StatusCode};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_common::ApiTokenId;
use matos_core::domain::api_token::{ApiToken, IssuedApiToken, service::CreateApiToken};
use matos_handlers::{ApiError, AppState, Caller, auth::ApiTokenAuth};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath)]
#[typed_path("/api/v1/tokens")]
pub struct TokensPath;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/tokens/{token_id}")]
pub struct TokenPath {
    pub token_id: ApiTokenId,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateTokenRequest {
    /// What the token is for, e.g. `github-actions`; at most 100 characters.
    pub name: String,
    /// `matos:read` (safe methods only) and/or `matos:write` (every method).
    pub scopes: Vec<String>,
    /// Lifetime in seconds, between 60 and 31622400; 90 days by default.
    pub expires_in: Option<i64>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TokenResponse {
    pub id: ApiTokenId,
    pub name: String,
    pub scopes: Vec<String>,
    /// FerrisKey subject of the member the token acts as.
    pub member_subject: String,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

impl From<ApiToken> for TokenResponse {
    fn from(token: ApiToken) -> Self {
        Self {
            id: token.id,
            scopes: token
                .scopes
                .names()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            name: token.name.as_str().to_owned(),
            member_subject: token.member_subject,
            expires_at: token.expires_at,
            created_at: token.created_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CreatedTokenResponse {
    pub id: ApiTokenId,
    pub name: String,
    /// The bearer secret, shown this once: only its hash is stored.
    pub token: String,
    pub scopes: Vec<String>,
    pub expires_at: DateTime<Utc>,
}

impl From<IssuedApiToken> for CreatedTokenResponse {
    fn from(IssuedApiToken { token, secret }: IssuedApiToken) -> Self {
        Self {
            id: token.id,
            name: token.name.as_str().to_owned(),
            token: secret.expose().to_owned(),
            scopes: token
                .scopes
                .names()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            expires_at: token.expires_at,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TokenListResponse {
    pub items: Vec<TokenResponse>,
}

fn refuse_api_tokens(auth: Option<Extension<ApiTokenAuth>>) -> Result<(), ApiError> {
    match auth {
        Some(_) => Err(ApiError::Forbidden(Some(
            "API tokens are managed from a signed-in session, not with an API token".into(),
        ))),
        None => Ok(()),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/tokens",
    operation_id = "createApiToken",
    tag = super::TAG,
    request_body = CreateTokenRequest,
    responses(
        (status = 201, description = "The new token with its secret, shown this once", body = CreatedTokenResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "Called with an API token, or by an agent acting for a member", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "The member already holds the most active tokens allowed", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "An invalid name, scope or lifetime", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn create_handler(
    _: TokensPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    auth: Option<Extension<ApiTokenAuth>>,
    Json(request): Json<CreateTokenRequest>,
) -> Result<(StatusCode, Json<CreatedTokenResponse>), ApiError> {
    refuse_api_tokens(auth)?;
    let issued = state
        .usecase
        .create_api_token(
            caller.subject(),
            CreateApiToken {
                name: request.name,
                scopes: request.scopes,
                expires_in: request.expires_in,
            },
        )
        .await?;
    Ok((StatusCode::CREATED, Json(issued.into())))
}

#[utoipa::path(
    get,
    path = "/api/v1/tokens",
    operation_id = "listApiTokens",
    tag = super::TAG,
    responses(
        (status = 200, description = "The active tokens, without their secret: the caller's own, or the whole organization's for an administrator", body = TokenListResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "Called by an agent acting for a member", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn list_handler(
    _: TokensPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<TokenListResponse>, ApiError> {
    let tokens = state.usecase.list_api_tokens(caller.subject()).await?;
    Ok(Json(TokenListResponse {
        items: tokens.into_iter().map(TokenResponse::from).collect(),
    }))
}

#[utoipa::path(
    delete,
    path = "/api/v1/tokens/{token_id}",
    operation_id = "revokeApiToken",
    tag = super::TAG,
    params(("token_id" = ApiTokenId, Path, description = "Token identifier")),
    responses(
        (status = 204, description = "The token is revoked and stops working at once"),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "Called with an API token, or by an agent acting for a member", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such token among those the caller may revoke", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn revoke_handler(
    TokenPath { token_id }: TokenPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    auth: Option<Extension<ApiTokenAuth>>,
) -> Result<StatusCode, ApiError> {
    refuse_api_tokens(auth)?;
    state
        .usecase
        .revoke_api_token(caller.subject(), token_id)
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
