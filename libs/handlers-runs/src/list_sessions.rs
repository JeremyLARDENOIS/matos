use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_common::{AgentId, CardId, RunId, SessionId};
use matos_core::{
    CardSession,
    domain::{
        runner::harness_name,
        session::{
            Integration, Session, integration_mode_name,
            review::{ReviewLoop, SessionReview},
        },
    },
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
    pub review: SessionReviewResponse,
}

/// Where the review of the session's work by another agent stands.
#[derive(Debug, Serialize, ToSchema)]
pub struct SessionReviewResponse {
    /// `reviewing`, `correcting` (the objections went back to the author),
    /// `approved`, `changes_requested` (objections nobody sends back),
    /// `human_review` (no independent reviewer: a person reviews) or
    /// `waiting_decision` (the loop stopped: a person decides); absent while
    /// no review loop runs.
    pub state: Option<String>,
    /// Corrections sent back to the author in this cycle.
    pub rounds: u32,
    /// Why the loop waits for a decision.
    pub reason: Option<String>,
    /// The session's latest review; only in the card's list of sessions.
    pub last: Option<ReviewResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ReviewResponse {
    /// The reviewer's turn.
    pub run_id: RunId,
    /// The reviewer's CLI, `claude` or `codex`.
    pub harness: String,
    /// The reviewer runs on the author's own CLI.
    pub reduced_independence: bool,
    /// Started by the loop rather than by a person.
    pub automatic: bool,
    pub created_at: DateTime<Utc>,
    /// Absent while the review runs.
    pub finished_at: Option<DateTime<Utc>>,
    /// The commit reviewed.
    pub head: Option<String>,
    /// `approved` or `changes_requested`; absent while it runs, or when the
    /// review gave no verdict.
    pub verdict: Option<String>,
    pub summary: Option<String>,
    pub objections: Vec<ObjectionResponse>,
    /// The acceptance criteria, as the reviewer checked them.
    pub criteria: Vec<CriterionResponse>,
    /// Why the review gave no verdict.
    pub failure: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ObjectionResponse {
    pub file: Option<String>,
    pub line: Option<u32>,
    pub text: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CriterionResponse {
    pub text: String,
    pub met: bool,
}

impl SessionReviewResponse {
    fn of(review: ReviewLoop, last: Option<SessionReview>) -> Self {
        Self {
            state: review.state.map(|state| state.as_str().to_owned()),
            rounds: review.rounds,
            reason: review.reason,
            last: last.map(ReviewResponse::from),
        }
    }
}

impl From<SessionReview> for ReviewResponse {
    fn from(review: SessionReview) -> Self {
        let (finished_at, head, verdict) = match review.outcome {
            Some(outcome) => (
                Some(outcome.finished_at),
                outcome.head,
                Some(outcome.verdict),
            ),
            None => (None, None, None),
        };
        let (verdict, summary, objections, criteria, failure) = match verdict {
            Some(Ok(verdict)) => (
                Some(verdict.verdict.as_str().to_owned()),
                verdict.summary,
                verdict.objections,
                verdict.criteria,
                None,
            ),
            Some(Err(failure)) => (None, None, Vec::new(), Vec::new(), Some(failure)),
            None => (None, None, Vec::new(), Vec::new(), None),
        };
        Self {
            run_id: review.run_id,
            harness: harness_name(review.harness).to_owned(),
            reduced_independence: review.reduced_independence,
            automatic: review.automatic,
            created_at: review.created_at,
            finished_at,
            head,
            verdict,
            summary,
            objections: objections
                .into_iter()
                .map(|objection| ObjectionResponse {
                    file: objection.file,
                    line: objection.line,
                    text: objection.text,
                })
                .collect(),
            criteria: criteria
                .into_iter()
                .map(|criterion| CriterionResponse {
                    text: criterion.text,
                    met: criterion.met,
                })
                .collect(),
            failure,
        }
    }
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
        Self::of(session, None)
    }
}

impl From<CardSession> for SessionResponse {
    fn from(listed: CardSession) -> Self {
        Self::of(listed.session, listed.last_review)
    }
}

impl SessionResponse {
    fn of(session: Session, last_review: Option<SessionReview>) -> Self {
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
            review: SessionReviewResponse::of(session.review, last_review),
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
        items: sessions.into_iter().map(SessionResponse::from).collect(),
    }))
}
