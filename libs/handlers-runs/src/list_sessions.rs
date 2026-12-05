use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_common::{AgentId, CardId, SessionId};
use matos_core::domain::{
    runner::harness_name,
    session::{Integration, Session, integration_mode_name},
};
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/sessions")]
pub struct CardSessionsPath {
    pub card_id: CardId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionListResponse {
    /// The card's sessions, newest first.
    pub items: Vec<SessionResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionResponse {
    pub id: SessionId,
    pub card_id: CardId,
    pub agent_id: AgentId,
    /// The runner that keeps the session's working copy.
    pub runner_id: String,
    /// `claude` or `codex`.
    pub harness: String,
    /// The branch the session commits to, in the runner's working copy.
    pub branch: String,
    /// `active`, `closed` (the next turn opens a new session) or `lost` (the
    /// runner lost the working copy).
    pub status: String,
    /// The CLI's own session, resumed by the next turn; absent before the
    /// first turn started the CLI.
    pub cli_session_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub last_turn_at: Option<DateTime<Utc>>,
    pub integration: SessionIntegrationResponse,
}

/// The latest integration of the session's branch.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionIntegrationResponse {
    /// An integration waits for the runner's answer.
    pub pending: bool,
    /// `pull_request` or `direct`, as last asked.
    pub mode: Option<String>,
    /// The branch it lands on, as last asked.
    pub target_branch: Option<String>,
    /// Whether the last answered integration succeeded; absent before any.
    pub ok: Option<bool>,
    /// When an integration last succeeded.
    pub integrated_at: Option<DateTime<Utc>>,
    /// The pull request of the last successful integration in that mode.
    pub url: Option<String>,
    /// Why the last integration failed, or the runner's note on it.
    pub reason: Option<String>,
}

impl SessionIntegrationResponse {
    fn of(integration: Integration, now: DateTime<Utc>) -> Self {
        Self {
            pending: integration.is_waiting(now),
            mode: integration
                .mode
                .map(|mode| integration_mode_name(mode).to_owned()),
            target_branch: integration.target,
            ok: integration.ok,
            integrated_at: integration.integrated_at,
            url: integration.url,
            reason: integration.reason,
        }
    }
}

impl From<Session> for SessionResponse {
    fn from(session: Session) -> Self {
        Self {
            id: session.id,
            card_id: session.card_id,
            agent_id: session.agent_id,
            runner_id: session.runner_id.as_str().to_owned(),
            harness: harness_name(session.harness).to_owned(),
            branch: session.branch,
            status: session.status.as_str().to_owned(),
            cli_session_id: session.cli_session_id,
            created_at: session.created_at,
            last_turn_at: session.last_turn_at,
            integration: SessionIntegrationResponse::of(session.integration, Utc::now()),
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/cards/{card_id}/sessions",
    operation_id = "listCardSessions",
    tag = super::RUNNERS_TAG,
    params(("card_id" = CardId, Path, description = "Card identifier")),
    responses(
        (status = 200, description = "The card's sessions on the runners, newest first", body = SessionListResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller may not read the card", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    CardSessionsPath { card_id }: CardSessionsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<SessionListResponse>, ApiError> {
    let sessions = state
        .usecase
        .list_card_sessions(caller.subject(), card_id)
        .await?;
    Ok(Json(SessionListResponse {
        items: sessions
            .into_iter()
            .map(|listed| SessionResponse::from(listed.session))
            .collect(),
    }))
}
