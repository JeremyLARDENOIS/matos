use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use matos_common::{CardId, SessionId};
use matos_core::{IntegrateSession, domain::session::IntegrationMode};
use matos_handlers::{ApiError, AppState, Caller, RunnerHandle};
use matos_runner_protocol::{Job, SessionIntegrated};
use serde::Deserialize;
use utoipa::ToSchema;

use crate::list_sessions::SessionResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/cards/{card_id}/sessions/{session_id}/integrate")]
pub struct IntegrateSessionPath {
    pub card_id: CardId,
    pub session_id: SessionId,
}

#[derive(Debug, Clone, Copy, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum IntegrationModeRequest {
    /// Push the session branch and open a pull request with `gh` on the
    /// runner.
    PullRequest,
    /// Rebase on the target branch and push there, fast forward only.
    Direct,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct IntegrateSessionRequest {
    /// Unset, the API's `RUNNER_INTEGRATION_MODE`.
    #[serde(default)]
    pub mode: Option<IntegrationModeRequest>,
    /// Unset, the API's `RUNNER_TARGET_BRANCH`, else the session's base
    /// branch.
    #[serde(default)]
    pub target_branch: Option<String>,
}

const UNSENT_REASON: &str =
    "matos n'a pas pu envoyer l'intégration au runner : Iggy est-il joignable ?";

#[utoipa::path(
    post,
    path = "/api/v1/cards/{card_id}/sessions/{session_id}/integrate",
    operation_id = "integrateCardSession",
    tag = super::RUNNERS_TAG,
    params(
        ("card_id" = CardId, Path, description = "Card identifier"),
        ("session_id" = SessionId, Path, description = "Session identifier"),
    ),
    request_body = IntegrateSessionRequest,
    responses(
        (status = 202, description = "The session's runner was asked to integrate its branch; its answer lands on the session and as a comment on the card", body = SessionResponse),
        (status = 422, description = "Invalid target branch", body = matos_handlers::errors::ApiErrorResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "The caller may not start the card's agent", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such card, or no such session on it", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "The session is closed, has not worked yet, has a turn going, or waits for another integration; or runners are not enabled", body = matos_handlers::errors::ApiErrorResponse),
        (status = 503, description = "The job could not reach the runner", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    IntegrateSessionPath {
        card_id,
        session_id,
    }: IntegrateSessionPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    runner: Option<Extension<RunnerHandle>>,
    body: Option<Json<IntegrateSessionRequest>>,
) -> Result<(axum::http::StatusCode, Json<SessionResponse>), ApiError> {
    let Some(Extension(RunnerHandle(runners))) = runner else {
        return Err(ApiError::Conflict(
            "les sessions s'intègrent sur les runners : AGENT_EXECUTOR=runner n'est pas actif"
                .into(),
        ));
    };
    let request = body.map(|Json(body)| body).unwrap_or_default();
    let queued = state
        .usecase
        .integrate_card_session(
            caller.subject(),
            card_id,
            session_id,
            IntegrateSession {
                mode: request.mode.map(|mode| match mode {
                    IntegrationModeRequest::PullRequest => IntegrationMode::PullRequest,
                    IntegrationModeRequest::Direct => IntegrationMode::Direct,
                }),
                target_branch: request.target_branch,
            },
            &runners.settings,
        )
        .await?;
    let job = queued.job.clone();
    if let Err(error) = runners.jobs.send(Job::SessionIntegrate(job.clone())).await {
        tracing::error!(%session_id, %error, "the integration did not reach its runner");
        let unsent = SessionIntegrated {
            integration_id: job.integration_id,
            session_id: job.session_id,
            ok: false,
            mode: job.mode,
            url: None,
            reason: Some(UNSENT_REASON.to_owned()),
            head: None,
        };
        if let Err(error) = state.usecase.finish_session_integration(&unsent).await {
            tracing::warn!(%session_id, %error, "giving up the unsent integration failed");
        }
        return Err(ApiError::Busy(UNSENT_REASON.to_owned()));
    }
    Ok((
        axum::http::StatusCode::ACCEPTED,
        Json(queued.session.into()),
    ))
}
