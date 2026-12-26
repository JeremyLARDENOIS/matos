use chrono::{DateTime, Utc};
use matos_common::{CoreError, RunId};
use matos_core::{
    AgentTaskPipeline, ExecutePipeline, InterventionPipeline, MatosUseCase, MeetingPipeline,
    domain::{
        agent::ports::AgentRuntime,
        agent_task::ports::TaskRuntime,
        attachment::ports::FileReaders,
        delegation::ports::TokenExchanger,
        execution::ports::{CodeHost, TaskRunner},
        integration::{intervention::IntegratorRuntime, ports::IntegrationConnector},
        mcp::ports::{McpGateway, McpOAuth},
        similarity::ports::{Embedder, VectorStore},
        web::ports::PageReader,
    },
};

pub trait RunPipelines: Send + Sync + 'static {
    fn usecase(&self) -> &MatosUseCase;

    fn stale_before(&self) -> DateTime<Utc>;

    /// Card executions are paced apart from the other runs.
    fn is_execution(&self, run_id: RunId) -> impl Future<Output = Result<bool, CoreError>> + Send {
        self.usecase().is_execution_run(run_id)
    }

    fn execute(
        &self,
        run_id: RunId,
        traceparent: Option<&str>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send;
}

impl<R, X, E, V> RunPipelines for MeetingPipeline<R, X, E, V>
where
    R: AgentRuntime + 'static,
    X: TokenExchanger + 'static,
    E: Embedder + 'static,
    V: VectorStore + 'static,
{
    fn usecase(&self) -> &MatosUseCase {
        MeetingPipeline::usecase(self)
    }

    fn stale_before(&self) -> DateTime<Utc> {
        MeetingPipeline::stale_before(self)
    }

    fn execute(
        &self,
        run_id: RunId,
        traceparent: Option<&str>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send {
        MeetingPipeline::execute(self, run_id, traceparent)
    }
}

impl<T, H> RunPipelines for ExecutePipeline<T, H>
where
    T: TaskRunner + 'static,
    H: CodeHost + 'static,
{
    fn usecase(&self) -> &MatosUseCase {
        ExecutePipeline::usecase(self)
    }

    fn stale_before(&self) -> DateTime<Utc> {
        ExecutePipeline::stale_before(self)
    }

    fn execute(
        &self,
        run_id: RunId,
        traceparent: Option<&str>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send {
        ExecutePipeline::execute(self, run_id, traceparent)
    }
}

impl<R, C> RunPipelines for InterventionPipeline<R, C>
where
    R: IntegratorRuntime + 'static,
    C: IntegrationConnector + 'static,
{
    fn usecase(&self) -> &MatosUseCase {
        InterventionPipeline::usecase(self)
    }

    fn stale_before(&self) -> DateTime<Utc> {
        InterventionPipeline::stale_before(self)
    }

    fn execute(
        &self,
        run_id: RunId,
        traceparent: Option<&str>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send {
        InterventionPipeline::execute(self, run_id, traceparent)
    }
}

impl<R, O, G, H, D, W> RunPipelines for AgentTaskPipeline<R, O, G, H, D, W>
where
    R: TaskRuntime + 'static,
    O: McpOAuth + 'static,
    G: McpGateway + 'static,
    H: CodeHost + 'static,
    D: FileReaders + 'static,
    W: PageReader + 'static,
{
    fn usecase(&self) -> &MatosUseCase {
        AgentTaskPipeline::usecase(self)
    }

    fn stale_before(&self) -> DateTime<Utc> {
        AgentTaskPipeline::stale_before(self)
    }

    fn execute(
        &self,
        run_id: RunId,
        traceparent: Option<&str>,
    ) -> impl Future<Output = Result<(), CoreError>> + Send {
        AgentTaskPipeline::execute(self, run_id, traceparent)
    }
}

pub struct Dispatcher<M, E, I, A> {
    meeting: M,
    execution: E,
    intervention: I,
    agent_task: A,
}

impl<M, E, I, A> Dispatcher<M, E, I, A> {
    pub fn new(meeting: M, execution: E, intervention: I, agent_task: A) -> Self {
        Self {
            meeting,
            execution,
            intervention,
            agent_task,
        }
    }
}

impl<M: RunPipelines, E: RunPipelines, I: RunPipelines, A: RunPipelines> RunPipelines
    for Dispatcher<M, E, I, A>
{
    fn usecase(&self) -> &MatosUseCase {
        self.meeting.usecase()
    }

    fn stale_before(&self) -> DateTime<Utc> {
        self.meeting
            .stale_before()
            .min(self.execution.stale_before())
            .min(self.intervention.stale_before())
            .min(self.agent_task.stale_before())
    }

    async fn execute(&self, run_id: RunId, traceparent: Option<&str>) -> Result<(), CoreError> {
        let usecase = self.meeting.usecase();
        if usecase.is_agent_task_run(run_id).await? {
            self.agent_task.execute(run_id, traceparent).await
        } else if usecase.is_intervention_run(run_id).await? {
            self.intervention.execute(run_id, traceparent).await
        } else if usecase.is_execution_run(run_id).await? {
            self.execution.execute(run_id, traceparent).await
        } else {
            self.meeting.execute(run_id, traceparent).await
        }
    }
}
