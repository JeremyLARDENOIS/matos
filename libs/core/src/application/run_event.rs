use matos_common::{CoreError, OrganizationId, RunId};
use matos_macros::transactional;

use super::{MatosUseCase, agent_task_trail::rebuilt};
use crate::domain::{
    authorization::Subject,
    run::{
        event::{RunEvent, SequencedRunEvent},
        ports::{RunEventRepository, StepRepository},
        service::RunService,
    },
};

const LIST_LIMIT_MAX: u32 = 1000;

impl MatosUseCase {
    #[transactional(run_event)]
    pub async fn append_run_events(
        &self,
        organization_id: OrganizationId,
        run_id: RunId,
        events: Vec<SequencedRunEvent>,
    ) -> Result<(), CoreError> {
        let mut run_event_repository = run_event_repository;
        run_event_repository
            .append(organization_id, run_id, &events)
            .await
    }

    #[transactional(run_event)]
    pub(super) async fn stored_run_events(
        &self,
        organization_id: OrganizationId,
        run_id: RunId,
        after_seq: i64,
        limit: u32,
    ) -> Result<Vec<RunEvent>, CoreError> {
        let mut run_event_repository = run_event_repository;
        run_event_repository
            .list_after(organization_id, run_id, after_seq, limit)
            .await
    }

    #[transactional(transcript, run, run_event, step, emitter, authz)]
    pub async fn list_run_events(
        &self,
        subject: Subject,
        run_id: RunId,
        after_seq: i64,
        limit: u32,
    ) -> Result<Vec<RunEvent>, CoreError> {
        let organization_id = subject.organization_id;
        let limit = limit.clamp(1, LIST_LIMIT_MAX);
        let overview = RunService::new(transcript_repository, run_repository, emitter, authz)
            .get(subject, run_id)
            .await?;
        let mut run_event_repository = run_event_repository;
        let stored = run_event_repository
            .list_after(organization_id, run_id, after_seq, limit)
            .await?;
        let recorded = !stored.is_empty()
            || (after_seq > 0
                && !run_event_repository
                    .list_after(organization_id, run_id, 0, 1)
                    .await?
                    .is_empty());
        if recorded {
            return Ok(stored);
        }
        let mut step_repository = step_repository;
        let steps = step_repository.list(run_id).await?;
        Ok(rebuilt(&overview.run, &steps)
            .into_iter()
            .filter(|event| event.seq > after_seq)
            .take(limit as usize)
            .collect())
    }
}
