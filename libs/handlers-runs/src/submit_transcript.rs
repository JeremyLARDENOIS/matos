use axum::{Extension, Json, extract::State, http::StatusCode};
use axum_extra::routing::TypedPath;
use chrono::NaiveDate;
use matos_common::{ClientId, CoreError, ProjectId, RunId, TranscriptId};
use matos_core::{
    AgentDelegation,
    domain::{
        client::links::LinkChoice,
        run::service::SubmitTranscript,
        transcript::{MeetingMetadata, Participant},
    },
};
use matos_handlers::{ApiError, AppState, Caller};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(TypedPath)]
#[typed_path("/api/v1/transcripts")]
pub struct TranscriptsPath;

#[derive(Debug, Deserialize, ToSchema)]
pub struct SubmitTranscriptRequest {
    pub title: String,
    pub body: String,
    pub meeting_date: Option<NaiveDate>,
    pub participants: Option<Vec<ParticipantRequest>>,
    pub repository: Option<String>,
    pub client_id: Option<ClientId>,
    pub project_id: Option<ProjectId>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(untagged)]
pub enum ParticipantRequest {
    Name(String),
    Person { name: String, role: Option<String> },
}

impl TryFrom<ParticipantRequest> for Participant {
    type Error = CoreError;

    fn try_from(request: ParticipantRequest) -> Result<Self, Self::Error> {
        match request {
            ParticipantRequest::Name(name) => Self::new(&name, None),
            ParticipantRequest::Person { name, role } => Self::new(&name, role.as_deref()),
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SubmitTranscriptResponse {
    pub transcript_id: TranscriptId,
    pub run_id: RunId,
}

#[utoipa::path(
    post,
    path = "/api/v1/transcripts",
    operation_id = "submitTranscript",
    tag = super::TAG,
    request_body = SubmitTranscriptRequest,
    responses(
        (status = 202, description = "Stored; a run is queued on it", body = SubmitTranscriptResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "Not allowed", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "Empty or oversized title or transcript, invalid participants or repository, unknown or archived client or project, or a client that is not the project's", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    _: TranscriptsPath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<SubmitTranscriptRequest>,
) -> Result<(StatusCode, Json<SubmitTranscriptResponse>), ApiError> {
    let participants = request
        .participants
        .unwrap_or_default()
        .into_iter()
        .map(Participant::try_from)
        .collect::<Result<_, _>>()?;
    let metadata = MeetingMetadata::new(request.meeting_date, participants, request.repository)?;
    let command = SubmitTranscript {
        subject: caller.subject(),
        title: request.title,
        body: request.body,
        metadata,
        choice: LinkChoice {
            client_id: request.client_id,
            project_id: request.project_id,
        },
    };
    let submitted = match &state.delegation {
        Some(delegation) => {
            state
                .usecase
                .submit_transcript_delegated(
                    command,
                    AgentDelegation {
                        exchanger: &delegation.exchanger,
                        issuer: &caller.organization.issuer_url,
                        user_token: &caller.token,
                        agents: &delegation.agents,
                    },
                )
                .await?
        }
        None => state.usecase.submit_transcript(command).await?,
    };
    Ok((
        StatusCode::ACCEPTED,
        Json(SubmitTranscriptResponse {
            transcript_id: submitted.transcript_id,
            run_id: submitted.run_id,
        }),
    ))
}
