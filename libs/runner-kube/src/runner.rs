use std::{net::IpAddr, time::Duration};

use k8s_openapi::api::{
    batch::v1::Job,
    core::v1::{PersistentVolumeClaim, Pod, Secret},
};
use kube::{
    Api, Client, Resource,
    api::{DeleteParams, ListParams, LogParams, PostParams},
};
use matos_common::{CoreError, RunId};
use matos_core::domain::execution::{TaskLine, TaskOutcome, TaskSpec, ports::TaskRunner};
use tokio::sync::mpsc;

use crate::{
    cache::{CacheClaim, CacheMount, CacheUnavailable, await_bound, build_claim, is_bound},
    config::{CacheConfig, KubeRunnerConfig},
    error::RunnerError,
    logs::{Line, MAX_LINE_BYTES, parse_line, read_line},
    manifest::{ProxyHost, build_context_secret, build_job, build_secret, job_name, run_selector},
    status::{has_started, outcome},
};

const POLL_INTERVAL: Duration = Duration::from_secs(1);

fn delete_params() -> DeleteParams {
    DeleteParams::background().grace_period(0)
}

#[derive(Clone)]
pub struct KubeTaskRunner {
    client: Client,
    config: KubeRunnerConfig,
}

fn is_status(error: &kube::Error, code: u16) -> bool {
    matches!(error, kube::Error::Api(status) if status.code == code)
}

impl KubeTaskRunner {
    pub fn new(client: Client, config: KubeRunnerConfig) -> Self {
        Self { client, config }
    }
    pub async fn try_default(config: KubeRunnerConfig) -> Result<Self, RunnerError> {
        Ok(Self::new(Client::try_default().await?, config))
    }

    fn jobs(&self) -> Api<Job> {
        Api::namespaced(self.client.clone(), &self.config.namespace)
    }

    fn pods(&self) -> Api<Pod> {
        Api::namespaced(self.client.clone(), &self.config.namespace)
    }

    fn secrets(&self) -> Api<Secret> {
        Api::namespaced(self.client.clone(), &self.config.namespace)
    }

    fn claims(&self) -> Api<PersistentVolumeClaim> {
        Api::namespaced(self.client.clone(), &self.config.namespace)
    }

    async fn prepare_cache(
        &self,
        cache: &CacheConfig,
        spec: &TaskSpec,
        claim: &CacheClaim,
    ) -> Result<(), CacheUnavailable> {
        let claims = self.claims();
        if let Some(existing) = claims.get_opt(claim.name()).await? {
            return if is_bound(&existing) {
                Ok(())
            } else {
                Err(CacheUnavailable::Unbound)
            };
        }
        let wanted = build_claim(cache, &self.config.namespace, &spec.repository);
        match claims.create(&PostParams::default(), &wanted).await {
            Ok(_) => {}
            Err(error) if is_status(&error, 409) => {}
            Err(error) => return Err(error.into()),
        }
        await_bound(cache.bind_timeout, POLL_INTERVAL, || {
            claims.get(claim.name())
        })
        .await
    }

    async fn ensure_cache(&self, spec: &TaskSpec) -> Option<CacheClaim> {
        let cache = self.config.cache.as_ref()?;
        let claim = CacheClaim::of(&spec.repository);
        match self.prepare_cache(cache, spec, &claim).await {
            Ok(()) => Some(claim),
            Err(reason) => {
                tracing::warn!(
                    run_id = %spec.run_id,
                    repository = %spec.repository,
                    %reason,
                    "the build cache is unavailable, the run starts without it"
                );
                None
            }
        }
    }

    async fn resolve_proxy(&self) -> Result<Option<ProxyHost>, RunnerError> {
        let (host, port) = self
            .config
            .proxy_endpoint()
            .ok_or_else(|| RunnerError::ProxyUrl(self.config.proxy_base_url.clone()))?;
        if host.parse::<IpAddr>().is_ok() {
            return Ok(None);
        }
        let ip = tokio::net::lookup_host((host.as_str(), port))
            .await
            .map_err(|error| RunnerError::ProxyLookup(host.clone(), error))?
            .next()
            .ok_or_else(|| RunnerError::ProxyUnresolved(host.clone()))?
            .ip();
        Ok(Some(ProxyHost { name: host, ip }))
    }

    async fn create_job(&self, spec: &TaskSpec) -> Result<Job, RunnerError> {
        let name = job_name(spec.run_id);
        let proxy = self.resolve_proxy().await?;
        let claim = self.ensure_cache(spec).await;
        let mount = claim
            .as_ref()
            .zip(self.config.cache.as_ref())
            .map(|(claim, cache)| CacheMount {
                claim,
                slots: cache.slots,
            });
        let job = build_job(&self.config, spec, proxy.as_ref(), mount)?;
        match self.jobs().create(&PostParams::default(), &job).await {
            Ok(job) => Ok(job),
            Err(error) if is_status(&error, 409) => Ok(self.jobs().get(&name).await?),
            Err(error) => Err(error.into()),
        }
    }

    async fn start_task(&self, spec: &TaskSpec) -> Result<(), RunnerError> {
        let job = self.create_job(spec).await?;
        let owner = job
            .controller_owner_ref(&())
            .ok_or_else(|| RunnerError::NoJobUid(job_name(spec.run_id)))?;
        let secret = build_secret(&self.config, spec, owner.clone());
        self.create_secret(&secret).await?;
        match build_context_secret(&self.config, spec, owner) {
            Some(context) => self.create_secret(&context).await,
            None => Ok(()),
        }
    }

    async fn create_secret(&self, secret: &Secret) -> Result<(), RunnerError> {
        match self.secrets().create(&PostParams::default(), secret).await {
            Ok(_) => Ok(()),
            Err(error) if is_status(&error, 409) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    async fn pod_of(&self, run_id: RunId) -> Result<Option<Pod>, RunnerError> {
        let list = self
            .pods()
            .list(&ListParams::default().labels(&run_selector(run_id)))
            .await?;
        Ok(list.items.into_iter().next())
    }

    async fn job(&self, name: &str) -> Result<Job, RunnerError> {
        match self.jobs().get(name).await {
            Err(error) if is_status(&error, 404) => Err(RunnerError::JobGone(name.to_owned())),
            other => Ok(other?),
        }
    }

    async fn wait_for_pod(&self, run_id: RunId) -> Result<Result<Pod, TaskOutcome>, RunnerError> {
        let name = job_name(run_id);
        loop {
            let pod = self.pod_of(run_id).await?;
            if let Some(pod) = pod.filter(has_started) {
                return Ok(Ok(pod));
            }
            let job = self.job(&name).await?;
            if let Some(ended) = outcome(&job, None) {
                return Ok(Err(ended));
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    async fn wait_for_outcome(&self, run_id: RunId) -> Result<TaskOutcome, RunnerError> {
        let name = job_name(run_id);
        loop {
            let job = self.job(&name).await?;
            if let Some(ended) = outcome(&job, self.pod_of(run_id).await?.as_ref()) {
                return Ok(ended);
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    async fn follow_task(
        &self,
        run_id: RunId,
        lines: mpsc::Sender<TaskLine>,
    ) -> Result<TaskOutcome, RunnerError> {
        let pod = match self.wait_for_pod(run_id).await? {
            Ok(pod) => pod,
            Err(ended) => return Ok(ended),
        };
        let Some(pod_name) = pod.metadata.name else {
            return self.wait_for_outcome(run_id).await;
        };
        let params = LogParams {
            follow: true,
            ..Default::default()
        };
        let stream = self.pods().log_stream(&pod_name, &params).await?;
        let mut stream = std::pin::pin!(stream);
        let mut listening = true;
        while let Some(line) = read_line(&mut stream, MAX_LINE_BYTES).await? {
            let text = match line {
                Line::Text(text) => text,
                Line::Oversize => {
                    tracing::warn!(run_id = %run_id, "dropping a task log line over {MAX_LINE_BYTES} bytes");
                    continue;
                }
            };
            let Some(parsed) = parse_line(&text) else {
                continue;
            };
            if listening && lines.send(parsed).await.is_err() {
                listening = false;
            }
        }
        self.wait_for_outcome(run_id).await
    }
}

impl TaskRunner for KubeTaskRunner {
    async fn start(&self, spec: &TaskSpec) -> Result<(), CoreError> {
        Ok(self.start_task(spec).await?)
    }

    async fn attach(&self, run_id: RunId) -> Result<bool, CoreError> {
        match self.jobs().get_opt(&job_name(run_id)).await {
            Ok(job) => Ok(job.is_some()),
            Err(error) => Err(RunnerError::from(error).into()),
        }
    }

    async fn follow(
        &self,
        run_id: RunId,
        lines: mpsc::Sender<TaskLine>,
    ) -> Result<TaskOutcome, CoreError> {
        Ok(self.follow_task(run_id, lines).await?)
    }

    async fn delete(&self, run_id: RunId) -> Result<(), CoreError> {
        match self
            .jobs()
            .delete(&job_name(run_id), &delete_params())
            .await
        {
            Ok(_) => Ok(()),
            Err(error) if is_status(&error, 404) => Ok(()),
            Err(error) => Err(RunnerError::from(error).into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_job_is_deleted_without_grace_in_the_background() {
        let params = delete_params();
        assert_eq!(params.grace_period_seconds, Some(0));
        assert!(matches!(
            params.propagation_policy,
            Some(kube::api::PropagationPolicy::Background)
        ));
    }
}
