use chrono::{DateTime, Utc};
use matos_common::{AgentId, CardId, CoreError, OrganizationId, RunId, SessionId};
use matos_macros::repository;
use uuid::Uuid;

use crate::{
    domain::{
        runner::{MISSED_HEARTBEATS, RunnerId, harness_from_name, harness_name},
        session::{
            Integration, Session, SessionStatus, integration_mode_from_name, integration_mode_name,
            ports::{IntegrationOutcome, IntegrationRequest, SessionRepository, StaleTurn},
            review::{
                CriterionCheck, Objection, ReviewLoop, ReviewOutcome, ReviewState, ReviewVerdict,
                SessionReview, Verdict,
            },
        },
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

pub const NOT_TAKEN_REASON: &str = "Le runner n'a pas pris le tour.";
pub const SILENT_REASON: &str = "Le runner ne donne plus signe de vie.";

struct SessionRow {
    id: Uuid,
    organization_id: Uuid,
    card_id: Uuid,
    agent_id: Uuid,
    runner_id: String,
    harness: String,
    cli_session_id: Option<String>,
    branch: String,
    status: String,
    created_at: DateTime<Utc>,
    last_turn_at: Option<DateTime<Utc>>,
    integration_id: Option<Uuid>,
    integration_requested_at: Option<DateTime<Utc>>,
    integration_mode: Option<String>,
    integration_target: Option<String>,
    integration_ok: Option<bool>,
    integrated_at: Option<DateTime<Utc>>,
    integration_url: Option<String>,
    integration_reason: Option<String>,
    review_state: Option<String>,
    review_rounds: i32,
    review_reason: Option<String>,
}

impl TryFrom<SessionRow> for Session {
    type Error = CoreError;

    fn try_from(row: SessionRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: SessionId(row.id),
            organization_id: OrganizationId(row.organization_id),
            card_id: CardId(row.card_id),
            agent_id: AgentId(row.agent_id),
            runner_id: RunnerId::try_from(row.runner_id)
                .map_err(|error| CoreError::Internal(error.to_string()))?,
            harness: harness_from_name(&row.harness)?,
            cli_session_id: row.cli_session_id,
            branch: row.branch,
            status: SessionStatus::try_from(row.status.as_str())?,
            created_at: row.created_at,
            last_turn_at: row.last_turn_at,
            integration: Integration {
                pending: row.integration_id,
                requested_at: row.integration_requested_at,
                mode: row
                    .integration_mode
                    .as_deref()
                    .map(integration_mode_from_name)
                    .transpose()?,
                target: row.integration_target,
                ok: row.integration_ok,
                integrated_at: row.integrated_at,
                url: row.integration_url,
                reason: row.integration_reason,
            },
            review: ReviewLoop {
                state: row
                    .review_state
                    .as_deref()
                    .map(ReviewState::try_from)
                    .transpose()?,
                rounds: u32::try_from(row.review_rounds).unwrap_or(0),
                reason: row.review_reason,
            },
        })
    }
}

struct ReviewRow {
    run_id: Uuid,
    session_id: Uuid,
    harness: String,
    reduced_independence: bool,
    automatic: bool,
    created_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
    head: Option<String>,
    verdict: Option<String>,
    summary: Option<String>,
    objections: serde_json::Value,
    criteria: serde_json::Value,
    failure: Option<String>,
}

impl TryFrom<ReviewRow> for SessionReview {
    type Error = CoreError;

    fn try_from(row: ReviewRow) -> Result<Self, Self::Error> {
        let outcome = match row.finished_at {
            None => None,
            Some(finished_at) => {
                let verdict = match row.verdict.as_deref() {
                    Some(verdict) => Ok(ReviewVerdict {
                        verdict: Verdict::try_from(verdict)?,
                        summary: row.summary,
                        objections: from_json::<Vec<Objection>>(row.objections)?,
                        criteria: from_json::<Vec<CriterionCheck>>(row.criteria)?,
                    }),
                    None => Err(row.failure.unwrap_or_default()),
                };
                Some(ReviewOutcome {
                    head: row.head,
                    verdict,
                    finished_at,
                })
            }
        };
        Ok(Self {
            run_id: RunId(row.run_id),
            session_id: SessionId(row.session_id),
            harness: harness_from_name(&row.harness)?,
            reduced_independence: row.reduced_independence,
            automatic: row.automatic,
            created_at: row.created_at,
            outcome,
        })
    }
}

fn to_json<T: serde::Serialize>(value: &T) -> Result<serde_json::Value, CoreError> {
    serde_json::to_value(value).map_err(|error| CoreError::Internal(error.to_string()))
}

fn from_json<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> Result<T, CoreError> {
    serde_json::from_value(value).map_err(|error| CoreError::Internal(error.to_string()))
}

#[repository(domain = Session, backend = Postgres)]
pub struct PgSessionRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgSessionRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl SessionRepository for PgSessionRepository<'_> {
    async fn insert(&mut self, session: &Session) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO sessions (id, organization_id, card_id, agent_id, runner_id, harness,
                                  cli_session_id, branch, status, created_at, last_turn_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
            "#,
            session.id.0,
            session.organization_id.0,
            session.card_id.0,
            session.agent_id.0,
            session.runner_id.as_str(),
            harness_name(session.harness),
            session.cli_session_id,
            session.branch,
            session.status.as_str(),
            session.created_at,
            session.last_turn_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(|error| match map_sqlx_error(error) {
            CoreError::Conflict(_) => CoreError::Conflict("session_already_active".into()),
            other => other,
        })
    }

    async fn find(&mut self, id: SessionId) -> Result<Option<Session>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            SessionRow,
            r#"
            SELECT id, organization_id, card_id, agent_id, runner_id, harness, cli_session_id,
                   branch, status, created_at, last_turn_at, integration_id,
                   integration_requested_at, integration_mode, integration_target,
                   integration_ok, integrated_at, integration_url, integration_reason,
                   review_state, review_rounds, review_reason
            FROM sessions
            WHERE id = $1
            "#,
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Session::try_from)
        .transpose()
    }

    async fn find_active(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
        agent_id: AgentId,
    ) -> Result<Option<Session>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            SessionRow,
            r#"
            SELECT id, organization_id, card_id, agent_id, runner_id, harness, cli_session_id,
                   branch, status, created_at, last_turn_at, integration_id,
                   integration_requested_at, integration_mode, integration_target,
                   integration_ok, integrated_at, integration_url, integration_reason,
                   review_state, review_rounds, review_reason
            FROM sessions
            WHERE organization_id = $1 AND card_id = $2 AND agent_id = $3 AND status = 'active'
            "#,
            organization_id.0,
            card_id.0,
            agent_id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Session::try_from)
        .transpose()
    }

    async fn list_of_card(
        &mut self,
        organization_id: OrganizationId,
        card_id: CardId,
    ) -> Result<Vec<Session>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            SessionRow,
            r#"
            SELECT id, organization_id, card_id, agent_id, runner_id, harness, cli_session_id,
                   branch, status, created_at, last_turn_at, integration_id,
                   integration_requested_at, integration_mode, integration_target,
                   integration_ok, integrated_at, integration_url, integration_reason,
                   review_state, review_rounds, review_reason
            FROM sessions
            WHERE organization_id = $1 AND card_id = $2
            ORDER BY created_at DESC, id DESC
            "#,
            organization_id.0,
            card_id.0,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(Session::try_from)
        .collect()
    }

    async fn has_unfinished_turn(&mut self, id: SessionId) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT EXISTS (
                SELECT 1 FROM runs WHERE session_id = $1 AND status IN ('queued', 'running')
            ) AS "unfinished!"
            "#,
            id.0,
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn of_run(&mut self, run_id: RunId) -> Result<Option<Session>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            SessionRow,
            r#"
            SELECT s.id, s.organization_id, s.card_id, s.agent_id, s.runner_id, s.harness,
                   s.cli_session_id, s.branch, s.status, s.created_at, s.last_turn_at,
                   s.integration_id, s.integration_requested_at, s.integration_mode,
                   s.integration_target, s.integration_ok, s.integrated_at, s.integration_url,
                   s.integration_reason, s.review_state, s.review_rounds, s.review_reason
            FROM sessions s
            JOIN runs r ON r.session_id = s.id
            WHERE r.id = $1
            "#,
            run_id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(Session::try_from)
        .transpose()
    }

    async fn attach_run(&mut self, id: SessionId, run_id: RunId) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let updated = sqlx::query!(
            "UPDATE runs SET session_id = $1 WHERE id = $2",
            id.0,
            run_id.0,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if updated.rows_affected() == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    async fn record_cli_session(
        &mut self,
        id: SessionId,
        cli_session_id: &str,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE sessions SET cli_session_id = $2 WHERE id = $1",
            id.0,
            cli_session_id,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn touch(&mut self, id: SessionId, at: DateTime<Utc>) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE sessions SET last_turn_at = GREATEST(COALESCE(last_turn_at, $2), $2)
            WHERE id = $1
            "#,
            id.0,
            at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn set_status(&mut self, id: SessionId, status: SessionStatus) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "UPDATE sessions SET status = $2 WHERE id = $1",
            id.0,
            status.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn request_integration(
        &mut self,
        id: SessionId,
        request: &IntegrationRequest,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE sessions
            SET integration_id = $2, integration_requested_at = $3, integration_mode = $4,
                integration_target = $5
            WHERE id = $1
            "#,
            id.0,
            request.id,
            request.at,
            integration_mode_name(request.mode),
            request.target,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn finish_integration(
        &mut self,
        id: SessionId,
        integration_id: Uuid,
        outcome: &IntegrationOutcome,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        let updated = sqlx::query!(
            r#"
            UPDATE sessions
            SET integration_id = NULL,
                integration_ok = $3,
                integrated_at = CASE WHEN $3 THEN $4 ELSE integrated_at END,
                integration_url = CASE WHEN $3 THEN $5 ELSE integration_url END,
                integration_reason = $6
            WHERE id = $1 AND integration_id = $2
            "#,
            id.0,
            integration_id,
            outcome.ok,
            outcome.at,
            outcome.url,
            outcome.reason,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn latest_turn(&mut self, id: SessionId) -> Result<Option<RunId>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT id FROM runs WHERE session_id = $1
            ORDER BY created_at DESC, id DESC
            LIMIT 1
            "#,
            id.0
        )
        .fetch_optional(&mut ***tx)
        .await
        .map(|found| found.map(RunId))
        .map_err(map_sqlx_error)
    }

    async fn lock_turn(
        &mut self,
        run_id: RunId,
    ) -> Result<Option<(OrganizationId, SessionId)>, CoreError> {
        let mut tx = self.tx.lock().await;
        let row = sqlx::query!(
            r#"
            SELECT organization_id, session_id AS "session_id!"
            FROM runs
            WHERE id = $1 AND session_id IS NOT NULL
            FOR UPDATE
            "#,
            run_id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(row.map(|row| {
            (
                OrganizationId(row.organization_id),
                SessionId(row.session_id),
            )
        }))
    }

    async fn latest_author_turn(&mut self, id: SessionId) -> Result<Option<RunId>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT r.id FROM runs r
            WHERE r.session_id = $1
              AND NOT EXISTS (SELECT 1 FROM session_reviews sr WHERE sr.run_id = r.id)
            ORDER BY r.created_at DESC, r.id DESC
            LIMIT 1
            "#,
            id.0
        )
        .fetch_optional(&mut ***tx)
        .await
        .map(|found| found.map(RunId))
        .map_err(map_sqlx_error)
    }

    async fn set_review(&mut self, id: SessionId, review: &ReviewLoop) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE sessions SET review_state = $2, review_rounds = $3, review_reason = $4
            WHERE id = $1
            "#,
            id.0,
            review.state.map(ReviewState::as_str),
            i32::try_from(review.rounds).unwrap_or(i32::MAX),
            review.reason,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn insert_review(&mut self, review: &SessionReview) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO session_reviews (run_id, session_id, harness, reduced_independence,
                                         automatic, created_at)
            VALUES ($1, $2, $3, $4, $5, $6)
            "#,
            review.run_id.0,
            review.session_id.0,
            harness_name(review.harness),
            review.reduced_independence,
            review.automatic,
            review.created_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn review_of_run(&mut self, run_id: RunId) -> Result<Option<SessionReview>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ReviewRow,
            r#"
            SELECT run_id, session_id, harness, reduced_independence, automatic, created_at,
                   finished_at, head, verdict, summary, objections, criteria, failure
            FROM session_reviews
            WHERE run_id = $1
            "#,
            run_id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(SessionReview::try_from)
        .transpose()
    }

    async fn finish_review(
        &mut self,
        run_id: RunId,
        outcome: &ReviewOutcome,
    ) -> Result<bool, CoreError> {
        let (verdict, summary, objections, criteria, failure) = match &outcome.verdict {
            Ok(verdict) => (
                Some(verdict.verdict.as_str()),
                verdict.summary.clone(),
                to_json(&verdict.objections)?,
                to_json(&verdict.criteria)?,
                None,
            ),
            Err(reason) => (
                None,
                None,
                serde_json::Value::Array(Vec::new()),
                serde_json::Value::Array(Vec::new()),
                Some(reason.clone()),
            ),
        };
        let mut tx = self.tx.lock().await;
        let updated = sqlx::query!(
            r#"
            UPDATE session_reviews
            SET finished_at = $2, head = $3, verdict = $4, summary = $5, objections = $6,
                criteria = $7, failure = $8
            WHERE run_id = $1 AND finished_at IS NULL
            "#,
            run_id.0,
            outcome.finished_at,
            outcome.head,
            verdict,
            summary,
            objections,
            criteria,
            failure,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(updated.rows_affected() == 1)
    }

    async fn latest_review(&mut self, id: SessionId) -> Result<Option<SessionReview>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ReviewRow,
            r#"
            SELECT run_id, session_id, harness, reduced_independence, automatic, created_at,
                   finished_at, head, verdict, summary, objections, criteria, failure
            FROM session_reviews
            WHERE session_id = $1
            ORDER BY created_at DESC, run_id DESC
            LIMIT 1
            "#,
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(SessionReview::try_from)
        .transpose()
    }

    async fn last_turn_queued_at(
        &mut self,
        id: SessionId,
    ) -> Result<Option<DateTime<Utc>>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_scalar!(
            r#"
            SELECT MAX(r.created_at) FROM runs r
            WHERE r.session_id = $1
              AND NOT EXISTS (SELECT 1 FROM session_reviews sr WHERE sr.run_id = r.id)
            "#,
            id.0
        )
        .fetch_one(&mut ***tx)
        .await
        .map_err(map_sqlx_error)
    }

    async fn stale_turns(
        &mut self,
        accept_before: DateTime<Utc>,
        now: DateTime<Utc>,
    ) -> Result<Vec<StaleTurn>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            SELECT r.id, r.organization_id, r.status
            FROM runs r
            JOIN sessions s ON s.id = r.session_id
            JOIN runners rn ON rn.id = s.runner_id
            WHERE (r.status = 'queued' AND r.created_at < $1)
               OR (r.status = 'running'
                   AND rn.last_seen_at + make_interval(secs => rn.heartbeat_secs * $3::int) < $2)
            ORDER BY r.created_at
            "#,
            accept_before,
            now,
            i32::try_from(MISSED_HEARTBEATS).unwrap_or(3),
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        Ok(rows
            .into_iter()
            .map(|row| StaleTurn {
                run_id: RunId(row.id),
                organization_id: OrganizationId(row.organization_id),
                reason: if row.status == "queued" {
                    NOT_TAKEN_REASON
                } else {
                    SILENT_REASON
                }
                .to_owned(),
            })
            .collect())
    }
}
