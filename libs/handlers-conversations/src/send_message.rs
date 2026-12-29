use std::convert::Infallible;

use axum::{
    Extension, Json,
    extract::State,
    response::sse::{Event, KeepAlive, Sse},
};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, Utc};
use futures_util::{Stream, stream};
use matos_common::{CardId, ConversationId, CoreError};
use matos_core::{
    MatosUseCase,
    domain::{
        attachment::ports::FileReaders,
        authorization::Subject,
        budget::{ReservationStatus, reservation::estimate},
        card::edit::EditCard,
        client::links::Change,
        conversation::{
            CAPTAIN_AGENT, MessageStatus,
            service::TurnOutcome,
            turn::{
                CaptainRuntime, TurnEnd, TurnError, TurnEvent, TurnLimits, TurnRequest, TurnSink,
                TurnState,
            },
        },
        delegation::{delegate_to_mcp, ports::TokenExchanger},
        execution::ports::CodeHost,
        provider::KeyRefusal,
    },
};
use matos_handlers::{ApiError, Caller};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::{dto::SendMessageRequest, state::ConversationsState, tools::ApiTools};

const BUFFER: usize = 64;
const ERROR_MAX_CHARS: usize = 300;

#[derive(TypedPath, Deserialize)]
#[typed_path("/api/v1/conversations/{id}/messages")]
pub struct MessagesPath {
    pub id: ConversationId,
}

struct ChannelSink {
    sender: mpsc::Sender<Event>,
    usecase: MatosUseCase,
    member: Subject,
    repositories: Vec<String>,
}

impl ChannelSink {
    async fn send(&self, name: &str, data: &Value) -> bool {
        match Event::default().event(name).json_data(data) {
            Ok(event) => self.sender.send(event).await.is_ok(),
            Err(_) => true,
        }
    }

    async fn open_repositories(&self, card_id: CardId) -> Result<(), CoreError> {
        if self.repositories.is_empty() {
            return Ok(());
        }
        let card = self
            .usecase
            .card_detail(self.member.clone(), card_id)
            .await?
            .card;
        let mut edit = EditCard::new(card.version);
        edit.repositories = Change::Set(self.repositories.clone());
        self.usecase
            .edit_card(self.member.clone(), card_id, edit)
            .await
            .map(|_| ())
    }
}

impl TurnSink for ChannelSink {
    async fn emit(&self, event: TurnEvent) -> bool {
        match event {
            TurnEvent::Delta(text) => self.send("delta", &json!({ "text": text })).await,
            TurnEvent::ToolStarted {
                id,
                name,
                arguments,
            } => {
                self.send(
                    "tool",
                    &json!({ "phase": "start", "id": id, "name": name, "arguments": arguments }),
                )
                .await
            }
            TurnEvent::ToolFinished {
                id,
                name,
                succeeded,
                latency_ms,
                summary,
            } => {
                self.send(
                    "tool",
                    &json!({
                        "phase": "end",
                        "id": id,
                        "name": name,
                        "succeeded": succeeded,
                        "latency_ms": latency_ms,
                        "summary": summary,
                    }),
                )
                .await
            }
            TurnEvent::Card(card) => {
                if let Err(error) = self.open_repositories(CardId(card.card_id)).await {
                    tracing::error!(%error, card = %card.card_id, "the proposed card did not get the repositories of the conversation");
                }
                self.send(
                    "card",
                    &json!({ "card_id": card.card_id, "title": card.title }),
                )
                .await
            }
        }
    }
}

fn refusal(error: TurnError) -> ApiError {
    match error {
        TurnError::InProgress => ApiError::ConflictCode {
            code: "turn_in_progress",
            message: "another turn is already running in this conversation".into(),
        },
        TurnError::Full => ApiError::ConflictCode {
            code: "conversation_full",
            message: "this conversation reached its token limit: open a new one".into(),
        },
        TurnError::NotConfigured => ApiError::ConflictCode {
            code: "captain_not_configured",
            message: "no model serves the Captain: choose one in Settings > Models".into(),
        },
        TurnError::Refused(refusal) => ApiError::ConflictCode {
            code: match refusal {
                KeyRefusal::TokenOnly => "captain_needs_api_key",
                KeyRefusal::AccountUnusable => "captain_account_unusable",
            },
            message: refusal.message().into(),
        },
        TurnError::Core(error) => error.into(),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/conversations/{id}/messages",
    operation_id = "sendConversationMessage",
    tag = super::TAG,
    params(("id" = ConversationId, Path, description = "Conversation identifier")),
    request_body = SendMessageRequest,
    responses(
        (
            status = 200,
            description = "One turn, as a text/event-stream. Events: `delta` {text}; `tool` {phase: start|end, id, name, arguments | succeeded, latency_ms, summary}; `card` {card_id, title}; `done` {status, usage}; `error` {code, message}. The stream ends after `done` or `error`. Closing the connection interrupts the turn.",
            content_type = "text/event-stream",
            body = String
        ),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
        (status = 403, description = "Agents may not use conversations", body = matos_handlers::errors::ApiErrorResponse),
        (status = 404, description = "No such conversation for the caller", body = matos_handlers::errors::ApiErrorResponse),
        (status = 409, description = "turn_in_progress, conversation_full, captain_not_configured, captain_needs_api_key (its provider is only connected with a Claude Code token), captain_account_unusable (the account chosen for it was removed, disabled or belongs to someone else) or captain_unavailable", body = matos_handlers::errors::ApiErrorResponse),
        (status = 422, description = "Empty or oversized message, archived conversation, nothing to answer, or files that are not free PDF, audio or video uploads of the caller", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler<R, H, X, D>(
    MessagesPath { id }: MessagesPath,
    State(state): State<ConversationsState<R, H, X, D>>,
    Extension(caller): Extension<Caller>,
    Json(request): Json<SendMessageRequest>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ApiError>
where
    R: CaptainRuntime + 'static,
    H: CodeHost + 'static,
    X: TokenExchanger + 'static,
    D: FileReaders + 'static,
{
    let subject = caller.subject();
    let message = request.into_message()?;
    state
        .usecase
        .check_conversation_writable(subject.clone(), id)
        .await?;
    let target = state
        .usecase
        .captain_target(subject.clone())
        .await?
        .map_err(|missing| refusal(missing.into()))?;
    let exchanger = state
        .exchanger
        .clone()
        .ok_or_else(|| ApiError::ConflictCode {
            code: "captain_unavailable",
            message: "the API has no credentials to act as the Captain".into(),
        })?;
    let started = state
        .usecase
        .start_conversation_turn(subject.clone(), id, message)
        .await
        .map_err(refusal)?;
    let delegated = match delegate_to_mcp(
        exchanger.as_ref(),
        &caller.organization.issuer_url,
        &caller.token,
        CAPTAIN_AGENT,
    )
    .await
    {
        Ok(delegated) => delegated,
        Err(error) => {
            if let Err(release) = state
                .usecase
                .abandon_conversation_turn(subject, id, started.leased_at)
                .await
            {
                tracing::error!(%release, "the turn slot could not be freed");
            }
            return Err(match error {
                CoreError::Forbidden { reason } => ApiError::ConflictCode {
                    code: "captain_unavailable",
                    message: reason.unwrap_or_else(|| "the Captain may not act for you".into()),
                },
                other => other.into(),
            });
        }
    };
    let turn = TurnRequest {
        target,
        history: started.history,
        repositories: started.conversation.repositories.as_slice().to_vec(),
        documents: started.documents,
        mcp_token: delegated.token,
        traceparent: None,
        limits: TurnLimits::default(),
    };
    let (sender, receiver) = mpsc::channel(BUFFER);
    tokio::spawn(run_turn(
        state,
        subject,
        id,
        started.leased_at,
        turn,
        sender,
    ));
    let events = stream::unfold(receiver, |mut receiver| async move {
        receiver
            .recv()
            .await
            .map(|event| (Ok::<_, Infallible>(event), receiver))
    });
    Ok(Sse::new(events).keep_alive(KeepAlive::default()))
}

struct Finished {
    state: TurnState,
    status: MessageStatus,
    closing: Closing,
}

async fn run_turn<R, H, X, D>(
    state: ConversationsState<R, H, X, D>,
    subject: Subject,
    id: ConversationId,
    leased_at: DateTime<Utc>,
    turn: TurnRequest,
    sender: mpsc::Sender<Event>,
) where
    R: CaptainRuntime + 'static,
    H: CodeHost + 'static,
    X: TokenExchanger + 'static,
    D: FileReaders + 'static,
{
    let history_bytes: usize = turn.history.iter().map(|message| message.text.len()).sum();
    let estimate = estimate(
        &state
            .prices
            .price_of(turn.target.model.provider, &turn.target.model.model)
            .pricing,
        history_bytes,
        turn.limits.max_output_tokens,
    );
    let mut reservation_id = None;
    let held = match state
        .usecase
        .reserve_for_conversation(subject.organization_id, id, estimate)
        .await
    {
        Ok(reservation) => {
            reservation_id = Some(reservation.id);
            match reservation.status {
                ReservationStatus::Reserved => None,
                _ => Some(Closing::BudgetSpent(
                    "the monthly budget of the organization is spent".into(),
                )),
            }
        }
        Err(error) => {
            tracing::warn!(%error, "the budget could not be read, the turn is refused");
            Some(Closing::Failed(error))
        }
    };
    let finished = if let Some(closing) = held {
        Finished {
            state: TurnState::default(),
            status: MessageStatus::Failed,
            closing,
        }
    } else {
        run_worker(&state, &subject, id, &turn, &sender).await
    };
    let outcome = TurnOutcome {
        content: finished.state.content(),
        status: finished.status,
        usage: finished.state.usage.clone(),
        cost_micros: finished.state.cost_micros,
        model: turn.target.model.clone(),
        reservation_id,
    };
    close_turn(state, subject, id, leased_at, outcome, finished, sender).await
}

async fn run_worker<R, H, X, D>(
    state: &ConversationsState<R, H, X, D>,
    subject: &Subject,
    id: ConversationId,
    turn: &TurnRequest,
    sender: &mpsc::Sender<Event>,
) -> Finished
where
    R: CaptainRuntime + 'static,
    H: CodeHost + 'static,
    X: TokenExchanger + 'static,
    D: FileReaders + 'static,
{
    let worker = tokio::spawn(execute(
        state.clone(),
        subject.clone(),
        turn.clone(),
        sender.clone(),
    ));
    match worker.await {
        Ok(finished) => finished,
        Err(join) => {
            tracing::error!(%join, conversation = %id, "the Captain's turn crashed");
            Finished {
                state: TurnState::default(),
                status: MessageStatus::Failed,
                closing: Closing::Failed(CoreError::Internal("the turn crashed".into())),
            }
        }
    }
}

async fn close_turn<R, H, X, D>(
    state: ConversationsState<R, H, X, D>,
    subject: Subject,
    id: ConversationId,
    leased_at: DateTime<Utc>,
    outcome: TurnOutcome,
    finished: Finished,
    sender: mpsc::Sender<Event>,
) {
    let stored = state
        .usecase
        .finish_conversation_turn(subject, id, leased_at, outcome)
        .await;
    if let Err(error) = &stored {
        tracing::error!(%error, conversation = %id, "the turn could not be stored");
    }
    let event = match (finished.closing, stored) {
        (Closing::Silent, _) => return,
        (_, Err(_)) => error_event("storage_failed", "the answer could not be saved"),
        (Closing::Done, Ok(())) => Event::default().event("done").json_data(json!({
            "status": "complete",
            "usage": {
                "input_tokens": finished.state.usage.input_tokens,
                "output_tokens": finished.state.usage.output_tokens,
                "cost_micros": finished.state.cost_micros,
            },
        })),
        (Closing::Failed(error), Ok(())) => {
            let message: String = error.to_string().chars().take(ERROR_MAX_CHARS).collect();
            error_event("provider_error", &message)
        }
        (Closing::BudgetSpent(message), Ok(())) => error_event("budget_spent", &message),
        (Closing::TimedOut, Ok(())) => error_event(
            "turn_timeout",
            "the Captain took too long to answer; what it produced is kept",
        ),
    };
    if let Ok(event) = event {
        let _ = sender.send(event).await;
    }
}

async fn execute<R, H, X, D>(
    state: ConversationsState<R, H, X, D>,
    subject: Subject,
    turn: TurnRequest,
    sender: mpsc::Sender<Event>,
) -> Finished
where
    R: CaptainRuntime + 'static,
    H: CodeHost + 'static,
    X: TokenExchanger + 'static,
    D: FileReaders + 'static,
{
    let sink = ChannelSink {
        sender,
        usecase: state.usecase.clone(),
        member: subject.clone(),
        repositories: turn.repositories.clone(),
    };
    let tools = ApiTools {
        usecase: state.usecase.clone(),
        code_host: state.code_host.clone(),
        subject: Subject {
            actor: Some(CAPTAIN_AGENT.to_owned()),
            ..subject.clone()
        },
        member: subject,
        documents: turn.documents.clone(),
        readers: state.readers.clone(),
    };
    let mut turn_state = TurnState::default();
    let result = tokio::time::timeout(
        state.deadline,
        state
            .runtime
            .run_turn(&turn, &tools, &sink, &mut turn_state),
    )
    .await;
    let (status, closing) = match result {
        Ok(Ok(TurnEnd::Completed)) => (MessageStatus::Complete, Closing::Done),
        Ok(Ok(TurnEnd::Interrupted)) => (MessageStatus::Interrupted, Closing::Silent),
        Ok(Err(error)) => {
            tracing::warn!(%error, "the Captain's turn failed");
            (MessageStatus::Failed, Closing::Failed(error))
        }
        Err(_) => {
            tracing::warn!("the Captain's turn ran past its deadline");
            (MessageStatus::Failed, Closing::TimedOut)
        }
    };
    Finished {
        state: turn_state,
        status,
        closing,
    }
}

enum Closing {
    Done,
    Silent,
    TimedOut,
    BudgetSpent(String),
    Failed(CoreError),
}

fn error_event(code: &str, message: &str) -> Result<Event, axum::Error> {
    Event::default()
        .event("error")
        .json_data(json!({ "code": code, "message": message }))
}
