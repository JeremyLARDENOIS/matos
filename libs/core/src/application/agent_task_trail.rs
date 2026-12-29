use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId, RunId};
use tokio::sync::Mutex;

use super::{MatosUseCase, execute_stream::truncate_chars, intervene_pipeline::carried_calls};
use crate::domain::{
    integration::intervention::ToolAnswer,
    run::{
        Run, RunSubject,
        event::{RunEvent, RunEventDraft, SequencedRunEvent, TOOL_FIELD_MAX_CHARS},
        step::Step,
        stream::RunStreamNotice,
    },
};

const PAGE_OF_EVENTS: u32 = 1000;

/// What a tool gave the model, and the part of it the card may show.
pub(super) struct Answered {
    pub answer: ToolAnswer,
    pub excerpt: Option<String>,
}

impl From<ToolAnswer> for Answered {
    fn from(answer: ToolAnswer) -> Self {
        Self {
            answer,
            excerpt: None,
        }
    }
}

pub(super) struct Trail<'a> {
    usecase: &'a MatosUseCase,
    organization_id: OrganizationId,
    run_id: RunId,
    last_seq: Mutex<i64>,
}

impl<'a> Trail<'a> {
    pub async fn open(usecase: &'a MatosUseCase, run: &Run) -> Result<Self, CoreError> {
        let mut last_seq = 0;
        loop {
            let stored = usecase
                .stored_run_events(run.organization_id, run.id, last_seq, PAGE_OF_EVENTS)
                .await?;
            match stored.last() {
                Some(event) => last_seq = event.seq,
                None => break,
            }
        }
        Ok(Self {
            usecase,
            organization_id: run.organization_id,
            run_id: run.id,
            last_seq: Mutex::new(last_seq),
        })
    }

    pub async fn called(&self, tool: &str, arguments: String) -> String {
        self.record(|seq| {
            let id = call_id(seq);
            let draft = call(&id, tool, arguments);
            (id, draft)
        })
        .await
    }

    pub async fn answered(&self, id: String, tool: &str, answered: &Answered) {
        let answer = &answered.answer;
        let output = shown(tool, &answer.summary, answered.excerpt.as_deref());
        self.record(|_| ((), result(id, answer.succeeded, output)))
            .await;
    }

    async fn record<T>(&self, draft: impl FnOnce(i64) -> (T, RunEventDraft)) -> T {
        let mut last_seq = self.last_seq.lock().await;
        let seq = *last_seq + 1;
        let (value, draft) = draft(seq);
        let stored = self
            .usecase
            .append_run_events(
                self.organization_id,
                self.run_id,
                vec![SequencedRunEvent { seq, draft }],
            )
            .await;
        if let Err(error) = stored {
            tracing::warn!(run_id = %self.run_id, %error, "saving a call of the agent failed");
            return value;
        }
        *last_seq = seq;
        let notice = RunStreamNotice::Events {
            run: self.run_id.0,
            org: self.organization_id.0,
            last: seq,
        };
        if let Err(error) = self.usecase.publish_run_stream(&[notice]).await {
            tracing::warn!(run_id = %self.run_id, %error, "publishing the run stream failed");
        }
        value
    }
}

/// The events of a finished agent task that stored none, rebuilt from the
/// calls its step kept.
pub(super) fn rebuilt(run: &Run, steps: &[Step]) -> Vec<RunEvent> {
    if !matches!(run.subject, RunSubject::AgentTask { .. }) || run.finished_at.is_none() {
        return Vec::new();
    }
    steps
        .iter()
        .flat_map(|step| {
            carried_calls(Some(step))
                .into_iter()
                .map(|record| (step.started_at, record))
        })
        .zip((1..).step_by(2))
        .flat_map(|((at, record), seq)| {
            let id = call_id(seq);
            let output = shown(&record.name, &record.summary, None);
            [
                event(run, seq, at, call(&id, &record.name, record.arguments)),
                event(run, seq + 1, at, result(id, record.succeeded, output)),
            ]
        })
        .collect()
}

fn call_id(seq: i64) -> String {
    format!("call-{seq}")
}

fn call(id: &str, tool: &str, arguments: String) -> RunEventDraft {
    RunEventDraft::ToolUse {
        id: id.to_owned(),
        tool: tool.to_owned(),
        input: arguments,
        parent: None,
    }
}

fn result(id: String, succeeded: bool, output: String) -> RunEventDraft {
    RunEventDraft::ToolResult {
        id,
        succeeded,
        output,
        parent: None,
    }
}

fn shown(tool: &str, summary: &str, excerpt: Option<&str>) -> String {
    let summary = summary
        .strip_prefix(tool)
        .and_then(|rest| rest.strip_prefix(": "))
        .unwrap_or(summary);
    let output = match excerpt {
        Some(excerpt) => format!("{summary}\n\n{excerpt}"),
        None => summary.to_owned(),
    };
    truncate_chars(&output.replace('\0', ""), TOOL_FIELD_MAX_CHARS)
}

fn event(run: &Run, seq: i64, created_at: DateTime<Utc>, draft: RunEventDraft) -> RunEvent {
    RunEvent {
        run_id: run.id,
        organization_id: run.organization_id,
        seq,
        kind: draft.kind(),
        payload: draft.payload(),
        created_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_output_says_the_outcome_then_what_was_read_within_the_cap() {
        assert_eq!(
            shown(
                "read_page",
                "read_page: https://a.fr/ → 200 (7 caractères)",
                Some("Bon\0jour")
            ),
            "https://a.fr/ → 200 (7 caractères)\n\nBonjour"
        );
        assert_eq!(
            shown("mestier__list", "time budget spent", None),
            "time budget spent"
        );
        let long = shown("t", "t: ok", Some(&"é".repeat(TOOL_FIELD_MAX_CHARS)));
        assert_eq!(long.chars().count(), TOOL_FIELD_MAX_CHARS);
    }
}
