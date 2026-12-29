use std::sync::Arc;

use axum::{
    Extension, Json,
    body::to_bytes,
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
};
use axum_extra::routing::TypedPath;
use matos_core::{
    WebhookOutcome,
    domain::{
        agent::SecretToken,
        review_relaunch::signature::{SIGNATURE_HEADER, SignatureError, verify_signature_with_any},
    },
};
use matos_handlers::{ApiError, AppState};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::execute_card::CodeHostHandle;

pub const BODY_LIMIT_BYTES: usize = 1024 * 1024;
const EVENT_HEADER: &str = "x-github-event";
const DELIVERY_HEADER: &str = "x-github-delivery";
/// The id of the App a delivery comes from.
const APP_HEADER: &str = "x-github-hook-installation-target-id";

/// `GITHUB_WEBHOOK_SECRET`, tried after the secret GitHub gave the App at its
/// creation. With neither, the hook answers 404.
#[derive(Clone)]
pub struct WebhookSecret(pub Option<Arc<SecretToken>>);

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/github/webhook")]
pub struct GithubWebhookPath;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum GithubWebhookOutcome {
    Handled,
    Ignored,
    Duplicate,
    Queued,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GithubWebhookResponse {
    pub outcome: GithubWebhookOutcome,
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

#[utoipa::path(
    post,
    path = "/api/v1/github/webhook",
    operation_id = "receiveGithubWebhook",
    tag = super::TAG,
    request_body(content = String, description = "A GitHub App delivery, 1 MiB at most, signed in `X-Hub-Signature-256` with the secret GitHub gave the App (`X-GitHub-Hook-Installation-Target-ID`) or `GITHUB_WEBHOOK_SECRET`", content_type = "application/json"),
    responses(
        (status = 200, description = "The delivery (`X-GitHub-Delivery`) was received before: nothing is done", body = GithubWebhookResponse),
        (status = 202, description = "`handled`: a review or failing checks on a pull request a run opened relaunched the card's agent (at most twice automatically), noted the feedback on the card, or handed the card back to its member; `ignored`: another event, or a pull request Matos did not open; `queued`: an `issues`, `issue_comment` or `pull_request` event, waiting for the worker to start the routines whose GitHub trigger it matches", body = GithubWebhookResponse),
        (status = 400, description = "`X-GitHub-Event` or `X-GitHub-Delivery` is missing or invalid, or the payload does not decode", body = matos_handlers::errors::ApiErrorResponse),
        (status = 401, description = "The signature is missing or does not match", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "Neither the App nor `GITHUB_WEBHOOK_SECRET` has a secret: the hook is off", body = matos_handlers::errors::ApiErrorResponse),
        (status = 413, description = "The body is over 1 MiB", body = matos_handlers::errors::ApiErrorResponse),
    ),
)]
pub async fn handler(
    _: GithubWebhookPath,
    State(state): State<AppState>,
    Extension(CodeHostHandle(github)): Extension<CodeHostHandle>,
    Extension(WebhookSecret(secret)): Extension<WebhookSecret>,
    request: Request,
) -> Result<(StatusCode, Json<GithubWebhookResponse>), ApiError> {
    let (parts, body) = request.into_parts();
    let app_secret = match header(&parts.headers, APP_HEADER).and_then(|id| id.parse().ok()) {
        Some(app_id) => state.usecase.github_app_webhook_secret(app_id).await?,
        None => None,
    };
    let secrets: Vec<&[u8]> = app_secret
        .iter()
        .chain(secret.as_deref())
        .map(|secret| secret.expose().as_bytes())
        .collect();
    if secrets.is_empty() {
        return Err(ApiError::NotFound);
    }
    let body = to_bytes(body, BODY_LIMIT_BYTES)
        .await
        .map_err(|_| ApiError::PayloadTooLarge("the delivery is over 1 MiB".into()))?;
    verify_signature_with_any(&secrets, &body, header(&parts.headers, SIGNATURE_HEADER)).map_err(
        |error| {
            ApiError::Unauthorized(
                match error {
                    SignatureError::Missing => "the signature is missing",
                    SignatureError::Invalid => "the signature does not match",
                }
                .into(),
            )
        },
    )?;
    let event = header(&parts.headers, EVENT_HEADER)
        .ok_or_else(|| ApiError::BadRequest("X-GitHub-Event is missing".into()))?;
    let delivery = header(&parts.headers, DELIVERY_HEADER)
        .ok_or_else(|| ApiError::BadRequest("X-GitHub-Delivery is missing".into()))?;
    let outcome = state
        .usecase
        .receive_github_webhook(github.as_ref(), delivery, event, &body)
        .await
        .map_err(|error| match error {
            matos_common::CoreError::Invalid(message) => ApiError::BadRequest(message),
            other => other.into(),
        })?;
    let (status, outcome) = match outcome {
        WebhookOutcome::Duplicate => (StatusCode::OK, GithubWebhookOutcome::Duplicate),
        WebhookOutcome::Ignored => (StatusCode::ACCEPTED, GithubWebhookOutcome::Ignored),
        WebhookOutcome::Handled => (StatusCode::ACCEPTED, GithubWebhookOutcome::Handled),
        WebhookOutcome::Queued => (StatusCode::ACCEPTED, GithubWebhookOutcome::Queued),
    };
    Ok((status, Json(GithubWebhookResponse { outcome })))
}
