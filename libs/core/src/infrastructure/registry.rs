//! Maps a (domain, backend) pair to its repository. Each `Pg*Repository`
//! registers itself with `#[repository(domain = X, backend = Postgres)]`, and
//! `#[transactional]` resolves `<Backend as RepoFor<domain::X>>::Repo`.

use crate::infrastructure::postgres::SharedTx;

pub mod domain {
    pub struct ApiToken;
    pub struct AgentMemory;
    pub struct Approval;
    pub struct Artifact;
    pub struct Attachment;
    pub struct Audit;
    pub struct Budget;
    pub struct Card;
    pub struct CardComment;
    pub struct CardRouting;
    pub struct Checkpoint;
    pub struct Client;
    pub struct Conversation;
    pub struct Cost;
    pub struct CrewAgent;
    pub struct ConversationMessage;
    pub struct DecisionLog;
    pub struct DiffNote;
    pub struct GithubApp;
    pub struct GithubInstallation;
    pub struct GithubRoutineEvent;
    pub struct Inbox;
    pub struct InboxFeed;
    pub struct McpConnector;
    pub struct Member;
    pub struct ModelAssignment;
    pub struct NotificationDelivery;
    pub struct NotificationFeed;
    pub struct NotificationSettings;
    pub struct Organization;
    pub struct Project;
    pub struct PullRequestRelaunch;
    pub struct Receipt;
    pub struct Routine;
    pub struct RoutineRun;
    pub struct Run;
    pub struct RunEvent;
    pub struct Runner;
    pub struct Session;
    pub struct Skill;
    pub struct Source;
    pub struct SourceEvent;
    pub struct Step;
    pub struct TaskGrant;
    pub struct Transcript;
    pub struct WebhookDelivery;
    pub struct Worksite;
}

pub mod backend {
    pub struct Postgres;
}

pub type Backend = backend::Postgres;

pub trait RepoFor<D> {
    type Repo<'tx>;

    fn build<'tx>(tx: &SharedTx<'tx>) -> Self::Repo<'tx>;
}
