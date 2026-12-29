use chrono::{DateTime, NaiveDate, Utc};
use matos_common::{AgentId, CardCommentId, CardId, RunId, TranscriptId};
use matos_core::domain::{
    attachment::Attachment,
    card::{
        Card, CardComment, Column,
        attributes::{Criterion, Estimate, Priority},
        detail::CardDetail,
    },
    diff_note::{DiffNote, DiffNoteStatus, Side},
};
use matos_handlers_attachments::AttachmentResponse;
use matos_handlers_runs::response::{
    ClientRefResponse, ProjectRefResponse, RunResponse, link_refs,
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ColumnDto {
    Proposed,
    Todo,
    InProgress,
    Done,
    Rejected,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum PriorityDto {
    Low,
    Normal,
    High,
    Urgent,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum EstimateDto {
    Xs,
    S,
    M,
    L,
    Xl,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CriterionDto {
    pub text: String,
    pub done: bool,
}

impl From<Priority> for PriorityDto {
    fn from(priority: Priority) -> Self {
        match priority {
            Priority::Low => Self::Low,
            Priority::Normal => Self::Normal,
            Priority::High => Self::High,
            Priority::Urgent => Self::Urgent,
        }
    }
}

impl From<PriorityDto> for Priority {
    fn from(priority: PriorityDto) -> Self {
        match priority {
            PriorityDto::Low => Self::Low,
            PriorityDto::Normal => Self::Normal,
            PriorityDto::High => Self::High,
            PriorityDto::Urgent => Self::Urgent,
        }
    }
}

impl From<Estimate> for EstimateDto {
    fn from(estimate: Estimate) -> Self {
        match estimate {
            Estimate::Xs => Self::Xs,
            Estimate::S => Self::S,
            Estimate::M => Self::M,
            Estimate::L => Self::L,
            Estimate::Xl => Self::Xl,
        }
    }
}

impl From<EstimateDto> for Estimate {
    fn from(estimate: EstimateDto) -> Self {
        match estimate {
            EstimateDto::Xs => Self::Xs,
            EstimateDto::S => Self::S,
            EstimateDto::M => Self::M,
            EstimateDto::L => Self::L,
            EstimateDto::Xl => Self::Xl,
        }
    }
}

impl From<CriterionDto> for Criterion {
    fn from(criterion: CriterionDto) -> Self {
        Self {
            text: criterion.text,
            done: criterion.done,
        }
    }
}

impl From<&Criterion> for CriterionDto {
    fn from(criterion: &Criterion) -> Self {
        Self {
            text: criterion.text.clone(),
            done: criterion.done,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProvenanceResponse {
    pub transcript_id: TranscriptId,
    pub start: u32,
    pub end: u32,
    pub quote: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CardResponse {
    pub id: CardId,
    pub title: String,
    pub description: String,
    pub column: ColumnDto,
    pub provenance: Option<ProvenanceResponse>,
    pub created_by_run: Option<RunId>,
    pub created_by_subject: String,
    /// Client id of the agent that proposed the card, when one did.
    pub created_by_agent: Option<String>,
    pub repository_hint: Option<String>,
    pub client: Option<ClientRefResponse>,
    pub project: Option<ProjectRefResponse>,
    pub acceptance_criteria: Vec<CriterionDto>,
    pub priority: PriorityDto,
    pub due_date: Option<NaiveDate>,
    /// FerrisKey subject of the member the card is assigned to.
    pub assignee_subject: Option<String>,
    pub labels: Vec<String>,
    /// `owner/name` of the repositories the task gives its agent access to,
    /// in the order they were picked; the first one is where it works first.
    pub repositories: Vec<String>,
    pub estimate: Option<EstimateDto>,
    /// The agent of the team registry the card is assigned to.
    pub assignee_agent_id: Option<AgentId>,
    /// The model chosen for the card, in place of the agent's; null when its
    /// runs take the agent's.
    pub model: Option<String>,
    /// The card this one is a subtask of.
    pub parent_id: Option<CardId>,
    pub version: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub attachments: Vec<AttachmentResponse>,
}

impl CardResponse {
    pub fn with_attachments(mut self, attachments: &[Attachment]) -> Self {
        self.attachments = attachments
            .iter()
            .filter(|attachment| attachment.comment_id.is_none())
            .map(AttachmentResponse::from)
            .collect();
        self
    }
}

impl From<Column> for ColumnDto {
    fn from(column: Column) -> Self {
        match column {
            Column::Proposed => Self::Proposed,
            Column::Todo => Self::Todo,
            Column::InProgress => Self::InProgress,
            Column::Done => Self::Done,
            Column::Rejected => Self::Rejected,
        }
    }
}

impl From<ColumnDto> for Column {
    fn from(column: ColumnDto) -> Self {
        match column {
            ColumnDto::Proposed => Self::Proposed,
            ColumnDto::Todo => Self::Todo,
            ColumnDto::InProgress => Self::InProgress,
            ColumnDto::Done => Self::Done,
            ColumnDto::Rejected => Self::Rejected,
        }
    }
}

impl From<Card> for CardResponse {
    fn from(card: Card) -> Self {
        let (client, project) = link_refs(&card.links);
        Self {
            id: card.id,
            title: card.title.as_str().to_owned(),
            description: card.description,
            column: card.column.into(),
            provenance: card.provenance.map(|p| ProvenanceResponse {
                transcript_id: p.transcript_id,
                start: p.start,
                end: p.end,
                quote: p.quote,
            }),
            created_by_run: card.created_by_run,
            created_by_subject: card.created_by.subject,
            created_by_agent: card.created_by.actor,
            repository_hint: card.repository_hint.map(|hint| hint.to_string()),
            client,
            project,
            acceptance_criteria: card
                .attributes
                .acceptance_criteria
                .as_slice()
                .iter()
                .map(CriterionDto::from)
                .collect(),
            priority: card.attributes.priority.into(),
            due_date: card.attributes.due_date,
            assignee_subject: card.attributes.assignee_subject,
            labels: card.attributes.labels.as_slice().to_vec(),
            repositories: card.attributes.repositories.as_slice().to_vec(),
            estimate: card.attributes.estimate.map(Into::into),
            assignee_agent_id: card.attributes.assignee_agent_id,
            model: card
                .attributes
                .model
                .as_ref()
                .map(|model| model.as_str().to_owned()),
            parent_id: card.attributes.parent_id,
            version: card.version,
            created_at: card.created_at,
            updated_at: card.updated_at,
            attachments: Vec::new(),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CommentResponse {
    pub id: CardCommentId,
    pub body: String,
    pub author_subject: String,
    /// Client id of the agent that wrote the comment, when one did.
    pub author_actor: Option<String>,
    pub created_at: DateTime<Utc>,
    pub attachments: Vec<AttachmentResponse>,
}

impl CommentResponse {
    pub fn with_attachments(mut self, attachments: &[Attachment]) -> Self {
        self.attachments = attachments
            .iter()
            .filter(|attachment| attachment.comment_id == Some(self.id))
            .map(AttachmentResponse::from)
            .collect();
        self
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CardDetailResponse {
    pub card: CardResponse,
    /// Oldest first.
    pub comments: Vec<CommentResponse>,
    /// The run that proposed the card, then its executions, newest first.
    pub runs: Vec<RunResponse>,
    /// How the card found its agent when it was sent with `auto`.
    pub routing: Option<crate::routing::RoutingResponse>,
}

impl From<CardComment> for CommentResponse {
    fn from(comment: CardComment) -> Self {
        Self {
            id: comment.id,
            body: comment.body,
            author_subject: comment.author.subject,
            author_actor: comment.author.actor,
            created_at: comment.created_at,
            attachments: Vec::new(),
        }
    }
}

impl CardDetailResponse {
    pub fn new(detail: CardDetail, attachments: &[Attachment]) -> Self {
        Self {
            card: CardResponse::from(detail.card).with_attachments(attachments),
            comments: detail
                .comments
                .into_iter()
                .map(|comment| CommentResponse::from(comment).with_attachments(attachments))
                .collect(),
            runs: detail.runs.into_iter().map(Into::into).collect(),
            routing: None,
        }
    }

    pub fn with_routing(
        mut self,
        routing: Option<&matos_core::domain::routing::CardRouting>,
    ) -> Self {
        self.routing = routing.map(Into::into);
        self
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DiffNoteSideDto {
    New,
    Old,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DiffNoteStatusDto {
    Draft,
    Sent,
    Resolved,
}

impl From<Side> for DiffNoteSideDto {
    fn from(side: Side) -> Self {
        match side {
            Side::New => Self::New,
            Side::Old => Self::Old,
        }
    }
}

impl From<DiffNoteSideDto> for Side {
    fn from(side: DiffNoteSideDto) -> Self {
        match side {
            DiffNoteSideDto::New => Self::New,
            DiffNoteSideDto::Old => Self::Old,
        }
    }
}

impl From<DiffNoteStatus> for DiffNoteStatusDto {
    fn from(status: DiffNoteStatus) -> Self {
        match status {
            DiffNoteStatus::Draft => Self::Draft,
            DiffNoteStatus::Sent => Self::Sent,
            DiffNoteStatus::Resolved => Self::Resolved,
        }
    }
}

impl From<DiffNoteStatusDto> for DiffNoteStatus {
    fn from(status: DiffNoteStatusDto) -> Self {
        match status {
            DiffNoteStatusDto::Draft => Self::Draft,
            DiffNoteStatusDto::Sent => Self::Sent,
            DiffNoteStatusDto::Resolved => Self::Resolved,
        }
    }
}

/// A member's note on lines of a diff.
#[derive(Debug, Serialize, ToSchema)]
pub struct DiffNoteResponse {
    pub id: Uuid,
    pub card_id: CardId,
    /// The run whose diff was commented; null once that run is deleted.
    pub run_id: Option<RunId>,
    /// The step of that run, its checkpoint number.
    pub step_id: Option<i32>,
    /// `owner/name`, for a run over several repositories.
    pub repository: Option<String>,
    pub path: String,
    /// From 1, `start_line <= end_line`.
    pub start_line: i32,
    pub end_line: i32,
    pub side: DiffNoteSideDto,
    pub body: String,
    pub status: DiffNoteStatusDto,
    pub author_subject: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub sent_at: Option<DateTime<Utc>>,
    pub resolved_at: Option<DateTime<Utc>>,
}

impl From<DiffNote> for DiffNoteResponse {
    fn from(note: DiffNote) -> Self {
        Self {
            id: note.id.0,
            card_id: note.card_id,
            run_id: note.anchor.run_id,
            step_id: note.anchor.step_id,
            repository: note.anchor.repository.as_ref().map(ToString::to_string),
            path: note.anchor.path.as_str().to_owned(),
            start_line: note.anchor.lines.start(),
            end_line: note.anchor.lines.end(),
            side: note.anchor.side.into(),
            body: note.body.as_str().to_owned(),
            status: note.status.into(),
            author_subject: note.author_subject,
            created_at: note.created_at,
            updated_at: note.updated_at,
            sent_at: note.sent_at,
            resolved_at: note.resolved_at,
        }
    }
}
