use axum::{
    http::{Method, StatusCode, header::WWW_AUTHENTICATE},
    response::{IntoResponse, Response},
};
use matos_common::RunId;

use crate::credentials::CredentialsError;

const BUDGET_MESSAGE: &str = "The organization's monthly budget is reached. An admin can grant an override to let the run go on.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorWire {
    Anthropic,
    OpenAi,
    Google,
}

impl ErrorWire {
    fn budget_body(self) -> serde_json::Value {
        match self {
            Self::Anthropic => serde_json::json!({
                "type": "error",
                "error": {"type": "budget_exceeded", "message": BUDGET_MESSAGE},
            }),
            Self::OpenAi => serde_json::json!({
                "error": {
                    "type": "budget_exceeded",
                    "code": "budget_exceeded",
                    "message": BUDGET_MESSAGE,
                },
            }),
            Self::Google => serde_json::json!({
                "error": {
                    "code": 402,
                    "status": "RESOURCE_EXHAUSTED",
                    "message": BUDGET_MESSAGE,
                },
            }),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProxyError {
    #[error("unauthorized: {reason}")]
    Unauthorized { reason: &'static str },
    #[error("forbidden: {reason}")]
    Forbidden { run_id: RunId, reason: &'static str },
    #[error("bad request: {reason}")]
    BadRequest { run_id: RunId, reason: &'static str },
    #[error("request body too large")]
    TooLarge { run_id: RunId },
    #[error("too many requests in flight")]
    TooManyRequests { run_id: RunId },
    #[error("budget spent")]
    BudgetSpent { run_id: RunId, wire: ErrorWire },
    #[error("budget check unavailable")]
    BudgetUnavailable { run_id: RunId },
    #[error("credentials backend failed: {0}")]
    Credentials(#[from] CredentialsError),
    #[error("upstream unreachable: {0}")]
    Upstream(String),
}

impl ProxyError {
    pub fn forbidden(run_id: RunId, reason: &'static str) -> Self {
        Self::Forbidden { run_id, reason }
    }

    pub fn bad_request(run_id: RunId, reason: &'static str) -> Self {
        Self::BadRequest { run_id, reason }
    }

    pub fn log(&self, method: &Method, class: &str) {
        match self {
            Self::Unauthorized { reason } => {
                tracing::warn!(%method, class, reason, "request denied")
            }
            Self::Forbidden { run_id, reason } | Self::BadRequest { run_id, reason } => {
                tracing::warn!(run_id = %run_id, %method, class, reason, "request denied")
            }
            Self::TooLarge { run_id } => {
                tracing::warn!(run_id = %run_id, %method, class, reason = "body too large", "request denied")
            }
            Self::TooManyRequests { run_id } => {
                tracing::warn!(run_id = %run_id, %method, class, reason = "too many requests in flight", "request denied")
            }
            Self::BudgetSpent { run_id, .. } => {
                tracing::warn!(run_id = %run_id, %method, class, reason = "budget spent", "request denied")
            }
            Self::BudgetUnavailable { run_id } => {
                tracing::error!(run_id = %run_id, %method, class, "budget check failed, request refused")
            }
            Self::Credentials(error) => tracing::error!(%method, class, %error, "lookup failed"),
            Self::Upstream(error) => tracing::error!(%method, class, %error, "upstream failed"),
        }
    }
}

impl IntoResponse for ProxyError {
    fn into_response(self) -> Response {
        match self {
            // git sends credentials only after a Basic challenge.
            Self::Unauthorized { .. } => (
                StatusCode::UNAUTHORIZED,
                [(WWW_AUTHENTICATE, r#"Basic realm="matos""#)],
                "unauthorized",
            )
                .into_response(),
            Self::Forbidden { reason, .. } => (StatusCode::FORBIDDEN, reason).into_response(),
            Self::BadRequest { reason, .. } => (StatusCode::BAD_REQUEST, reason).into_response(),
            Self::TooLarge { .. } => {
                (StatusCode::PAYLOAD_TOO_LARGE, "request body too large").into_response()
            }
            Self::TooManyRequests { .. } => {
                (StatusCode::TOO_MANY_REQUESTS, "too many requests in flight").into_response()
            }
            Self::BudgetSpent { wire, .. } => {
                (StatusCode::PAYMENT_REQUIRED, axum::Json(wire.budget_body())).into_response()
            }
            Self::BudgetUnavailable { .. } => {
                (StatusCode::SERVICE_UNAVAILABLE, "budget check unavailable").into_response()
            }
            Self::Credentials(_) => {
                (StatusCode::BAD_GATEWAY, "credentials unavailable").into_response()
            }
            Self::Upstream(_) => (StatusCode::BAD_GATEWAY, "upstream unavailable").into_response(),
        }
    }
}
