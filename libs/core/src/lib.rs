extern crate self as matos_core;

pub mod application;
pub mod domain;
pub mod infrastructure;

pub use application::{
    AgentDelegation, AgentReaders, AgentTaskConfig, AgentTaskPipeline, AgentTaskSource,
    DelegateSubtask, ExecuteConfig, ExecutePipeline, ExecutionContext, Executor, FixCiRefusal,
    IdentitySweep, InterventionConfig, InterventionPipeline, LOCAL_ISSUER, MatosUseCase,
    MeetingPipeline, PipelineConfig, RouteCard, RoutedCard, RunCancellation, RunCardLinks,
    RunContext, RunDelegation, RunTimeline, StartedAgentRun, StartedExecution, StartedFix,
    StartedIntervention, SubmittedTranscript, WebhookOutcome,
};
pub use domain::organization::{Organization, OrganizationSlug};
