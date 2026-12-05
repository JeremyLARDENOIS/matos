//! The runners, when the API sends repository work to them
//! (`AGENT_EXECUTOR=runner`). Handlers find them as an optional request
//! extension: absent, repository work goes to the worker as before.

use std::sync::Arc;

use matos_bus_iggy::runner::RunnerJobs;
use matos_common::{OrganizationId, RunId};
use matos_core::{MatosUseCase, domain::runner::RunnerSettings};
use matos_runner_protocol::Job;

#[derive(Clone)]
pub struct RunnerHandle(pub Arc<Runners>);

pub struct Runners {
    pub jobs: RunnerJobs,
    pub settings: RunnerSettings,
}

impl Runners {
    /// Stops on its runner a run just cancelled in matos, when it is a turn
    /// of a session. The cancellation stands either way: a runner that
    /// misses it reports a turn matos no longer listens to.
    pub async fn cancel(
        &self,
        usecase: &MatosUseCase,
        organization_id: OrganizationId,
        run_id: RunId,
    ) {
        let cancel = match usecase.runner_cancel_of(organization_id, run_id).await {
            Ok(Some(cancel)) => cancel,
            Ok(None) => return,
            Err(error) => {
                tracing::warn!(%run_id, %error, "finding the runner of a cancelled run failed");
                return;
            }
        };
        if let Err(error) = self.jobs.send(Job::TurnCancel(cancel)).await {
            tracing::warn!(%run_id, %error, "the cancel did not reach the runner");
        }
    }
}
