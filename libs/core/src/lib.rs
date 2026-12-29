extern crate self as matos_core;

pub mod application;
pub mod domain;
pub mod infrastructure;

pub use application::{
    AgentDelegation, AgentReaders, AgentTaskConfig, AgentTaskPipeline, AgentTaskSource,
    CardSession, DelegateSubtask, ExecuteConfig, ExecutePipeline, ExecutionContext, Executor,
    FinishedTurn, FixCiRefusal, IdentitySweep, IntegrateSession, IntegratedSession,
    InterventionConfig, InterventionPipeline, LOCAL_ISSUER, LoopStep, MatosUseCase,
    MeetingPipeline, PipelineConfig, QueuedIntegration, QueuedTurn, RequestedReview, RouteCard,
    RoutedCard, RunCancellation, RunCardLinks, RunContext, RunDelegation, RunTimeline,
    StartedAgentRun, StartedExecution, StartedFix, StartedIntervention, SubmittedTranscript,
    TurnPosition, WebhookOutcome,
};
pub use domain::organization::{Organization, OrganizationSlug};
