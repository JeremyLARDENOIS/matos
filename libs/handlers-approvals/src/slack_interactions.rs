use axum::{
    Extension,
    body::Bytes,
    extract::{State, rejection::BytesRejection},
    http::{HeaderMap, StatusCode},
};
use axum_extra::routing::TypedPath;
use chrono::Utc;
use matos_core::{
    domain::notification::slack::{SlackInteraction, parse_interaction, verify_signature},
    infrastructure::notification::{SlackInteractivity, SlackReply},
};
use matos_handlers::{ApiError, AppState};

use crate::decide_approval::CodeHostHandle;

pub const INTERACTION_MAX_BYTES: usize = 64 * 1024;
const TIMESTAMP_HEADER: &str = "x-slack-request-timestamp";
const SIGNATURE_HEADER: &str = "x-slack-signature";

/// The Slack App's interactivity, `None` when Slack is not configured.
#[derive(Clone)]
pub struct SlackHandle(pub Option<SlackInteractivity>);

#[derive(TypedPath)]
#[typed_path("/api/v1/slack/interactions")]
pub struct SlackInteractionsPath;

fn header<'a>(headers: &'a HeaderMap, name: &str) -> Result<&'a str, ApiError> {
    headers
        .get(name)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| ApiError::Unauthorized(format!("missing {name}")))
}

fn body_of(body: Result<Bytes, BytesRejection>) -> Result<Bytes, ApiError> {
    let body = body.map_err(|rejection| {
        if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
            ApiError::PayloadTooLarge(format!("the body exceeds {INTERACTION_MAX_BYTES} bytes"))
        } else {
            ApiError::BadRequest(rejection.body_text())
        }
    })?;
    if body.len() > INTERACTION_MAX_BYTES {
        return Err(ApiError::PayloadTooLarge(format!(
            "the body exceeds {INTERACTION_MAX_BYTES} bytes"
        )));
    }
    Ok(body)
}

#[utoipa::path(
    post,
    path = "/api/v1/slack/interactions",
    operation_id = "receiveSlackInteraction",
    tag = super::TAG,
    params(
        ("X-Slack-Request-Timestamp" = String, Header, description = "Unix time Slack sent the request at; refused when more than 5 minutes off"),
        ("X-Slack-Signature" = String, Header, description = "`v0=` and the hex HMAC-SHA256 of `v0:{timestamp}:{body}` with the Slack App's signing secret"),
    ),
    request_body(
        content = String,
        content_type = "application/x-www-form-urlencoded",
        description = "Slack's interaction form, at most 64 KiB: its `payload` field holds the `block_actions` JSON. A click on Approuver or Refuser decides the approval named by the button's value, as the member whose notification settings link the clicking Slack user, through the same policy as `POST /api/v1/approvals/{approval_id}/decide`; the reply replaces the message (Approuvé par …, Refusé par …) or, when nothing was decided, is shown to the clicker only",
    ),
    responses(
        (status = 200, description = "Acknowledged; Matos answers through the interaction's `response_url`"),
        (status = 401, description = "A missing, invalid or stale Slack signature", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "Slack is not configured", body = matos_handlers::errors::ApiErrorResponse),
        (status = 413, description = "The body exceeds 64 KiB", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "An unreadable payload, or a `response_url` that is not Slack's", body = matos_handlers::errors::ApiErrorResponse),
    ),
)]
pub async fn handler(
    _: SlackInteractionsPath,
    State(state): State<AppState>,
    Extension(SlackHandle(slack)): Extension<SlackHandle>,
    Extension(CodeHostHandle(github)): Extension<CodeHostHandle>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<StatusCode, ApiError> {
    let Some(slack) = slack else {
        return Err(ApiError::NotFound);
    };
    let body = body_of(body)?;
    let timestamp = header(&headers, TIMESTAMP_HEADER)?;
    let signature = header(&headers, SIGNATURE_HEADER)?;
    verify_signature(
        slack.signing_secret(),
        timestamp,
        &body,
        signature,
        Utc::now(),
    )
    .map_err(|_| ApiError::Unauthorized("invalid Slack signature".into()))?;
    let SlackInteraction::Decide(decision) = parse_interaction(&body)? else {
        return Ok(StatusCode::OK);
    };
    if slack.trusted_response_url(&decision.response_url).is_none() {
        return Err(ApiError::BadRequest(
            "the response url is not Slack's".into(),
        ));
    }
    let outcome = state
        .usecase
        .decide_approval_from_slack(github.as_ref(), &decision)
        .await?;
    if let Err(error) = slack
        .respond(&decision.response_url, &SlackReply::from(&outcome))
        .await
    {
        tracing::warn!(%error, "the Slack reply was not delivered");
    }
    Ok(StatusCode::OK)
}
