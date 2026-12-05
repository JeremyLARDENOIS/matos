extern crate self as matos_core;

pub mod application;
pub mod domain;
pub mod infrastructure;

pub use application::{
    AgentDelegation, AgentTaskConfig, AgentTaskPipeline, AgentTaskSource, DelegateSubtask,
    ExecuteConfig, ExecutePipeline, ExecutionContext, Executor, FinishedTurn, IdentitySweep,
    IntegrateSession, IntegratedSession, InterventionConfig, InterventionPipeline, LOCAL_ISSUER,
    MatosUseCase, MeetingPipeline, PipelineConfig, QueuedIntegration, QueuedTurn, RunCancellation,
    RunCardLinks, RunContext, RunDelegation, RunTimeline, StartedAgentRun, StartedExecution,
    StartedIntervention, SubmittedTranscript, TurnPosition,
};
pub use domain::organization::{Organization, OrganizationSlug};
