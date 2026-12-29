use matos_common::{CoreError, OrganizationId, RunId};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::domain::{
    authorization::Subject,
    run::{
        checkpoint::{Checkpoint, CheckpointSummary, NewCheckpoint},
        ports::CheckpointRepository,
        service::RunService,
    },
};

impl MatosUseCase {
    #[transactional(checkpoint)]
    pub async fn store_run_checkpoints(
        &self,
        organization_id: OrganizationId,
        run_id: RunId,
        checkpoints: Vec<NewCheckpoint>,
    ) -> Result<(), CoreError> {
        let mut checkpoint_repository = checkpoint_repository;
        checkpoint_repository
            .store(organization_id, run_id, &checkpoints)
            .await
    }

    #[transactional(transcript, run, checkpoint, emitter, authz)]
    pub async fn list_run_checkpoints(
        &self,
        subject: Subject,
        run_id: RunId,
    ) -> Result<Vec<CheckpointSummary>, CoreError> {
        let organization_id = subject.organization_id;
        RunService::new(transcript_repository, run_repository, emitter, authz)
            .get(subject, run_id)
            .await?;
        let mut checkpoint_repository = checkpoint_repository;
        checkpoint_repository.list(organization_id, run_id).await
    }

    #[transactional(transcript, run, checkpoint, emitter, authz)]
    pub async fn get_run_checkpoint(
        &self,
        subject: Subject,
        run_id: RunId,
        seq: i32,
    ) -> Result<Checkpoint, CoreError> {
        let organization_id = subject.organization_id;
        RunService::new(transcript_repository, run_repository, emitter, authz)
            .get(subject, run_id)
            .await?;
        let mut checkpoint_repository = checkpoint_repository;
        checkpoint_repository
            .find(organization_id, run_id, seq)
            .await?
            .ok_or(CoreError::NotFound)
    }
}
