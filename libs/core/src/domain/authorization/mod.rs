pub mod ports;

use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId, RunId};
use uuid::Uuid;

use self::ports::Authorizer;
use crate::domain::{card::Column, crew::Autonomy, integration::action::Access};

/// AuthZEN-shaped: who, does what, on which resource, in which run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessRequest {
    pub subject: Subject,
    pub action: Action,
    pub resource: Resource,
    /// The run on whose behalf the request is made, so its timeline can show
    /// the decision.
    pub run_id: Option<RunId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    /// FerrisKey subject of the human the request is made for.
    pub id: String,
    pub organization_id: OrganizationId,
    /// Client id of the agent acting for that human, when one is.
    pub actor: Option<String>,
    /// Holds the organization's `matos-admin` realm role.
    pub is_admin: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    TranscriptCreate,
    TranscriptionCreate,
    DocumentRead,
    RunRead,
    CardCreate,
    CardRead,
    CardUpdate {
        column: Column,
    },
    CardLink,
    CardEdit,
    CardComment,
    CardMove {
        from: Column,
        to: Column,
    },
    ProviderRead,
    ProviderManage,
    UserProviderManage,
    ModelsAssign,
    CardExecute {
        autonomy: Autonomy,
        allow_writes: bool,
    },
    CardDelegate,
    GithubManage,
    ClientRead,
    ClientManage,
    MemberRead,
    GithubRead,
    ConversationRead,
    ConversationWrite,
    IntegrationRead,
    IntegrationManage,
    IntegrationCall {
        access: Access,
    },
    CardIntervene,
    IntegrationRevert,
    AgentRead,
    AgentManage,
    McpConnectorManage,
    McpConnect,
    AgentRun {
        autonomy: Autonomy,
        allow_writes: bool,
    },
    McpCall {
        initiated: bool,
        granted: bool,
    },
    RunCancel {
        initiated: bool,
    },
    SkillRead,
    SkillManage {
        owned: bool,
    },
    ApprovalRead,
    ApprovalDecide {
        owned: bool,
    },
    ApprovalEnvelopeRead,
    ApprovalEnvelopeManage {
        owned: bool,
    },
    SourceRead,
    SourceManage {
        owned: bool,
    },
    RoutineRead,
    RoutineManage {
        owned: bool,
    },
    AuditRead,
    BudgetManage,
    InboxRead,
    ArtifactRead,
    AttachmentCreate,
    AttachmentRead,
    AttachmentDelete,
    CardDelete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resource {
    pub kind: ResourceKind,
    pub id: Option<Uuid>,
    pub organization_id: OrganizationId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResourceKind {
    Transcript,
    Transcription,
    Document,
    Run,
    Card,
    Provider,
    UserProvider,
    ModelAssignments,
    GithubInstallation,
    GithubApp,
    Client,
    Project,
    Member,
    Conversation,
    IntegrationInstance,
    Agent,
    McpConnector,
    Skill,
    Approval,
    Source,
    Routine,
    Audit,
    Budget,
    Inbox,
    Artifact,
    Attachment,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Deny { reason: String },
}

pub const READ_ACTIONS: [&str; 16] = [
    "run.read",
    "card.read",
    "provider.read",
    "conversation.read",
    "github.read",
    "integration.read",
    "agent.read",
    "skill.read",
    "approval.read",
    "approval.envelope.read",
    "source.read",
    "routine.read",
    "audit.read",
    "inbox.read",
    "artifact.read",
    "attachment.read",
];

impl Action {
    /// Executing a card with no agent behind it: no autonomy ceiling applies.
    pub const EXECUTE_UNCAPPED: Self = Self::CardExecute {
        autonomy: Autonomy::Auto,
        allow_writes: false,
    };

    pub fn is_read(self) -> bool {
        READ_ACTIONS.contains(&self.as_str())
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TranscriptCreate => "transcript.create",
            Self::TranscriptionCreate => "transcription.create",
            Self::DocumentRead => "document.read",
            Self::RunRead => "run.read",
            Self::CardCreate => "card.create",
            Self::CardRead => "card.read",
            Self::CardUpdate { .. } | Self::CardLink | Self::CardEdit => "card.update",
            Self::CardComment => "card.comment",
            Self::CardMove { .. } => "card.move",
            Self::ProviderRead => "provider.read",
            Self::ProviderManage => "provider.manage",
            Self::UserProviderManage => "user_provider.manage",
            Self::ModelsAssign => "models.assign",
            Self::CardExecute { .. } => "card.execute",
            Self::CardDelegate => "card.delegate",
            Self::GithubManage => "github.manage",
            Self::ClientRead => "client.read",
            Self::ClientManage => "client.manage",
            Self::MemberRead => "member.read",
            Self::GithubRead => "github.read",
            Self::ConversationRead => "conversation.read",
            Self::ConversationWrite => "conversation.write",
            Self::IntegrationRead => "integration.read",
            Self::IntegrationManage => "integration.manage",
            Self::IntegrationCall { .. } => "integration.call",
            Self::CardIntervene => "card.intervene",
            Self::IntegrationRevert => "integration.revert",
            Self::AgentRead => "agent.read",
            Self::AgentManage => "agent.manage",
            Self::McpConnectorManage => "mcp_connector.manage",
            Self::McpConnect => "mcp_connector.connect",
            Self::AgentRun { .. } => "agent.run",
            Self::McpCall { .. } => "mcp.call",
            Self::RunCancel { .. } => "run.cancel",
            Self::SkillRead => "skill.read",
            Self::SkillManage { .. } => "skill.manage",
            Self::ApprovalRead => "approval.read",
            Self::ApprovalDecide { .. } => "approval.decide",
            Self::ApprovalEnvelopeRead => "approval.envelope.read",
            Self::ApprovalEnvelopeManage { .. } => "approval.envelope.manage",
            Self::SourceRead => "source.read",
            Self::SourceManage { .. } => "source.manage",
            Self::RoutineRead => "routine.read",
            Self::RoutineManage { .. } => "routine.manage",
            Self::AuditRead => "audit.read",
            Self::BudgetManage => "budget.manage",
            Self::InboxRead => "inbox.read",
            Self::ArtifactRead => "artifact.read",
            Self::AttachmentCreate => "attachment.create",
            Self::AttachmentRead => "attachment.read",
            Self::AttachmentDelete => "attachment.delete",
            Self::CardDelete => "card.delete",
        }
    }
}

impl ResourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Transcript => "transcript",
            Self::Transcription => "transcription",
            Self::Document => "document",
            Self::Run => "run",
            Self::Card => "card",
            Self::Provider => "provider",
            Self::UserProvider => "user_provider",
            Self::ModelAssignments => "model_assignments",
            Self::GithubInstallation => "github_installation",
            Self::GithubApp => "github_app",
            Self::Client => "client",
            Self::Project => "project",
            Self::Member => "member",
            Self::Conversation => "conversation",
            Self::IntegrationInstance => "integration_instance",
            Self::Agent => "agent",
            Self::McpConnector => "mcp_connector",
            Self::Skill => "skill",
            Self::Approval => "approval",
            Self::Source => "source",
            Self::Routine => "routine",
            Self::Audit => "audit",
            Self::Budget => "budget",
            Self::Inbox => "inbox",
            Self::Artifact => "artifact",
            Self::Attachment => "attachment",
        }
    }
}

impl AccessRequest {
    pub fn new(subject: Subject, action: Action, kind: ResourceKind, id: Option<Uuid>) -> Self {
        let organization_id = subject.organization_id;
        Self {
            subject,
            action,
            resource: Resource {
                kind,
                id,
                organization_id,
            },
            run_id: None,
        }
    }

    pub fn in_run(mut self, run_id: Option<RunId>) -> Self {
        self.run_id = run_id;
        self
    }
}

/// A past decision of the policy decision point, as audited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecisionRecord {
    pub subject: String,
    pub actor: Option<String>,
    pub action: String,
    pub resource_kind: String,
    pub resource_id: Option<Uuid>,
    pub allowed: bool,
    pub reason: Option<String>,
    pub decided_at: DateTime<Utc>,
}

/// Asks the policy decision point and turns a denial into `Forbidden`.
pub async fn require<A: Authorizer>(
    authorizer: &A,
    request: AccessRequest,
) -> Result<(), CoreError> {
    match authorizer.evaluate(&request).await? {
        Decision::Allow => Ok(()),
        Decision::Deny { reason } => Err(CoreError::Forbidden {
            reason: Some(reason),
        }),
    }
}
