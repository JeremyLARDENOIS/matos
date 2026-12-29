use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use matos_common::RunId;
use matos_core::{
    RunTimeline,
    domain::{
        authorization::DecisionRecord,
        run::{
            StepKind,
            step::{Step, StepStatus, WriteOutput},
        },
    },
};
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::response::RunResponse;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/runs/{run_id}/timeline")]
pub struct RunTimelinePath {
    pub run_id: RunId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RunTimelineResponse {
    pub run: RunResponse,
    pub steps: Vec<StepResponse>,
    pub decisions: Vec<DecisionResponse>,
    pub totals: UsageTotals,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum StepStatusResponse {
    Running,
    Succeeded,
    Failed,
    Skipped,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct StepResponse {
    pub seq: i32,
    pub kind: String,
    pub status: StepStatusResponse,
    /// The agent that ran the step: "extractor", or an agent client id.
    pub agent: Option<String>,
    pub model: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_micros: i64,
    pub latency_ms: Option<i64>,
    pub error: Option<String>,
    /// A one-line account of what the step did or why it was skipped.
    pub detail: Option<String>,
    pub tool_calls: Vec<ToolCallResponse>,
    /// What an `execute` step produced; absent for the other steps.
    pub execution: Option<ExecutionResponse>,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Default, Serialize, Deserialize, ToSchema)]
pub struct ExecutionResponse {
    pub summary: Option<String>,
    pub branch: Option<String>,
    pub sha: Option<String>,
    pub pull_request: Option<String>,
    /// The pull request each repository got, by `owner/name`.
    #[serde(default)]
    pub pull_requests: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    pub no_changes: bool,
    #[serde(default)]
    pub dropped_tool_calls: u64,
    pub error: Option<String>,
    #[serde(default, deserialize_with = "lenient")]
    pub issue_context: Option<IssueContextResponse>,
    #[serde(default, deserialize_with = "lenient")]
    pub triage: Option<TriageResponse>,
}

fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum IssueContextResponse {
    Available {
        issues: Vec<IssueSummaryResponse>,
        left_out: u64,
        #[serde(default)]
        capped: bool,
    },
    Unavailable {
        reason: String,
    },
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct IssueSummaryResponse {
    pub number: u64,
    pub title: String,
    pub html_url: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct TriageResponse {
    pub entries: Vec<TriageEntryResponse>,
    pub refused: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct TriageEntryResponse {
    pub issue: u64,
    pub title: String,
    pub html_url: String,
    pub rank: u32,
    pub reason: String,
    pub size: TriageSizeResponse,
    pub depends_on: Vec<u64>,
    pub questions: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub enum TriageSizeResponse {
    S,
    M,
    L,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ToolCallResponse {
    pub tool: String,
    pub succeeded: bool,
    pub latency_ms: u64,
    pub summary: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DecisionResponse {
    pub action: String,
    pub actor: Option<String>,
    pub resource_kind: String,
    pub resource_id: Option<Uuid>,
    pub allowed: bool,
    pub reason: Option<String>,
    pub decided_at: DateTime<Utc>,
}

#[derive(Debug, Default, Serialize, ToSchema)]
pub struct UsageTotals {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_micros: i64,
}

impl From<RunTimeline> for RunTimelineResponse {
    fn from(timeline: RunTimeline) -> Self {
        let totals = timeline
            .steps
            .iter()
            .fold(UsageTotals::default(), |mut totals, step| {
                totals.input_tokens += step.usage.input_tokens;
                totals.output_tokens += step.usage.output_tokens;
                totals.cost_micros += step.cost_micros;
                totals
            });
        Self {
            run: timeline.run.into(),
            steps: timeline.steps.into_iter().map(StepResponse::from).collect(),
            decisions: timeline
                .decisions
                .into_iter()
                .map(DecisionResponse::from)
                .collect(),
            totals,
        }
    }
}

impl From<Step> for StepResponse {
    fn from(step: Step) -> Self {
        let tool_calls = step
            .output
            .as_ref()
            .and_then(|output| serde_json::from_value::<WriteOutput>(output.clone()).ok())
            .map(|output| {
                output
                    .tool_calls
                    .into_iter()
                    .map(|call| ToolCallResponse {
                        tool: call.tool,
                        succeeded: call.succeeded,
                        latency_ms: call.latency_ms,
                        summary: call.summary,
                    })
                    .collect()
            })
            .unwrap_or_default();
        let execution = (step.kind == StepKind::Execute)
            .then(|| {
                step.output
                    .as_ref()
                    .and_then(|output| serde_json::from_value(output.clone()).ok())
            })
            .flatten();
        Self {
            seq: step.seq,
            kind: step.kind.as_str().to_owned(),
            status: match step.status {
                StepStatus::Running => StepStatusResponse::Running,
                StepStatus::Succeeded => StepStatusResponse::Succeeded,
                StepStatus::Failed => StepStatusResponse::Failed,
                StepStatus::Skipped => StepStatusResponse::Skipped,
            },
            detail: step.output.as_ref().and_then(detail),
            agent: step.agent,
            model: (!step.usage.model.is_empty()).then_some(step.usage.model),
            input_tokens: step.usage.input_tokens,
            output_tokens: step.usage.output_tokens,
            cost_micros: step.cost_micros,
            latency_ms: step.latency_ms,
            error: step.error,
            tool_calls,
            execution,
            started_at: step.started_at,
            finished_at: step.finished_at,
        }
    }
}

fn detail(output: &serde_json::Value) -> Option<String> {
    if let Some(reason) = output.get("reason").and_then(|reason| reason.as_str()) {
        return Some(reason.to_owned());
    }
    let actions = output.get("actions")?.as_array()?.len();
    let unlocated = output
        .get("unlocated")
        .and_then(|value| value.as_array())
        .map_or(0, Vec::len);
    Some(format!(
        "{actions} action(s) anchored in the transcript, {unlocated} dropped (quote not found)"
    ))
}

impl From<DecisionRecord> for DecisionResponse {
    fn from(record: DecisionRecord) -> Self {
        Self {
            action: record.action,
            actor: record.actor,
            resource_kind: record.resource_kind,
            resource_id: record.resource_id,
            allowed: record.allowed,
            reason: record.reason,
            decided_at: record.decided_at,
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/runs/{run_id}/timeline",
    operation_id = "getRunTimeline",
    tag = super::TAG,
    params(("run_id" = RunId, Path, description = "Run identifier")),
    responses(
        (status = 200, description = "Steps, tool calls and policy decisions of the run", body = RunTimelineResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such run in the caller's organization", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    RunTimelinePath { run_id }: RunTimelinePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<RunTimelineResponse>, ApiError> {
    let timeline = state.usecase.run_timeline(caller.subject(), run_id).await?;
    Ok(Json(timeline.into()))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn an_execute_step_output_reads_as_an_execution() {
        let output = serde_json::json!({
            "tool_calls": [],
            "dropped_tool_calls": 3,
            "summary": "Ajout du CHANGELOG.",
            "branch": "matos/0a1b2c3d4e5f",
            "sha": "abc123",
            "pull_request": "https://github.com/acme/web/pull/7",
            "pull_requests": {
                "acme/web": "https://github.com/acme/web/pull/7",
                "acme/sdk": "https://github.com/acme/sdk/pull/2"
            },
            "no_changes": false,
            "job_started": true,
            "error": null
        });

        let execution: ExecutionResponse = serde_json::from_value(output).unwrap();

        assert_eq!(execution.branch.as_deref(), Some("matos/0a1b2c3d4e5f"));
        assert_eq!(
            execution.pull_request.as_deref(),
            Some("https://github.com/acme/web/pull/7")
        );
        assert_eq!(
            execution.pull_requests["acme/sdk"],
            "https://github.com/acme/sdk/pull/2"
        );
        assert_eq!(execution.dropped_tool_calls, 3);
        assert!(!execution.no_changes);
    }

    fn triage_json() -> serde_json::Value {
        serde_json::json!({
            "entries": [{
                "issue": 12,
                "title": "Fix save",
                "html_url": "https://github.com/acme/web/issues/12",
                "rank": 1,
                "reason": "bloquant",
                "size": "M",
                "depends_on": [14],
                "questions": ["Quel navigateur ?"]
            }],
            "refused": ["#99 : issue absente du contexte du run"]
        })
    }

    #[test]
    fn an_output_with_triage_and_issue_context_reads_both() {
        let output = serde_json::json!({
            "summary": "ok",
            "issue_context": {
                "status": "available",
                "issues": [{
                    "number": 12,
                    "title": "Fix save",
                    "html_url": "https://github.com/acme/web/issues/12"
                }],
                "left_out": 2
            },
            "triage": triage_json()
        });

        let execution: ExecutionResponse = serde_json::from_value(output).unwrap();

        let Some(IssueContextResponse::Available {
            issues, left_out, ..
        }) = execution.issue_context
        else {
            panic!("expected an available issue context");
        };
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].number, 12);
        assert_eq!(left_out, 2);
        let triage = execution.triage.unwrap();
        assert_eq!(triage.entries[0].rank, 1);
        assert!(matches!(triage.entries[0].size, TriageSizeResponse::M));
        assert_eq!(triage.entries[0].depends_on, [14]);
        assert_eq!(triage.entries[0].questions, ["Quel navigateur ?"]);
        assert_eq!(triage.refused.len(), 1);
    }

    #[test]
    fn an_output_without_the_keys_gives_none() {
        for output in [
            serde_json::json!({"summary": "ok"}),
            serde_json::json!({"summary": "ok", "issue_context": null, "triage": null}),
        ] {
            let execution: ExecutionResponse = serde_json::from_value(output).unwrap();

            assert!(execution.issue_context.is_none());
            assert!(execution.triage.is_none());
        }
    }

    #[test]
    fn an_unavailable_issue_context_reads_with_its_reason() {
        let output = serde_json::json!({
            "issue_context": {"status": "unavailable", "reason": "missing_permission"}
        });

        let execution: ExecutionResponse = serde_json::from_value(output).unwrap();

        let Some(IssueContextResponse::Unavailable { reason }) = execution.issue_context else {
            panic!("expected an unavailable issue context");
        };
        assert_eq!(reason, "missing_permission");
    }

    #[test]
    fn a_malformed_triage_or_context_gives_none_and_keeps_the_rest() {
        let output = serde_json::json!({
            "summary": "ok",
            "branch": "matos/abc",
            "issue_context": {"status": "weird"},
            "triage": {"entries": "nope"}
        });

        let execution: ExecutionResponse = serde_json::from_value(output).unwrap();

        assert!(execution.triage.is_none());
        assert!(execution.issue_context.is_none());
        assert_eq!(execution.summary.as_deref(), Some("ok"));
        assert_eq!(execution.branch.as_deref(), Some("matos/abc"));
    }

    #[test]
    fn the_core_serialization_reads_into_the_response_types() {
        use matos_core::domain::execution::{
            issue_context::{IssueContextProblem, IssueContextState, IssueSummary},
            triage::{Triage, TriageEntry, TriageSize},
        };

        let triage = Triage {
            entries: vec![TriageEntry {
                issue: 12,
                title: "Fix save".to_owned(),
                html_url: "https://github.com/acme/web/issues/12".to_owned(),
                rank: 1,
                reason: "bloquant".to_owned(),
                size: TriageSize::L,
                depends_on: vec![14],
                questions: vec!["Quel navigateur ?".to_owned()],
            }],
            refused: vec!["#99 : issue absente du contexte du run".to_owned()],
        };
        let available = IssueContextState::Available {
            issues: vec![IssueSummary {
                number: 12,
                title: "Fix save".to_owned(),
                html_url: "https://github.com/acme/web/issues/12".to_owned(),
            }],
            left_out: 3,
            capped: true,
        };
        let unavailable = IssueContextState::Unavailable {
            reason: IssueContextProblem::Unreachable,
        };

        let from_triage: ExecutionResponse = serde_json::from_value(
            serde_json::json!({"triage": serde_json::to_value(&triage).unwrap()}),
        )
        .unwrap();
        let from_available: ExecutionResponse = serde_json::from_value(
            serde_json::json!({"issue_context": serde_json::to_value(&available).unwrap()}),
        )
        .unwrap();
        let from_unavailable: ExecutionResponse = serde_json::from_value(
            serde_json::json!({"issue_context": serde_json::to_value(&unavailable).unwrap()}),
        )
        .unwrap();

        let read = from_triage.triage.unwrap();
        assert_eq!(read.entries[0].issue, 12);
        assert!(matches!(read.entries[0].size, TriageSizeResponse::L));
        assert_eq!(read.entries[0].depends_on, [14]);
        assert_eq!(read.refused, triage.refused);
        assert!(matches!(
            from_available.issue_context,
            Some(IssueContextResponse::Available {
                left_out: 3,
                capped: true,
                ..
            })
        ));
        let Some(IssueContextResponse::Unavailable { reason }) = from_unavailable.issue_context
        else {
            panic!("expected an unavailable issue context");
        };
        assert_eq!(reason, "unreachable");
    }
}
