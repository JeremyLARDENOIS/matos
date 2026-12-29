use std::sync::Arc;

use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, header::AUTHORIZATION},
};
use axum_extra::routing::TypedPath;
use matos_core::domain::attachment::{AttachmentId, ports::FileReaders};
use matos_handlers::ApiError;
use serde::{Deserialize, Serialize};

use crate::documents_state::DocumentsState;

#[derive(Deserialize, TypedPath)]
#[typed_path("/executor/documents/{id}")]
pub struct ExecutorDocumentPath {
    pub id: AttachmentId,
}

#[derive(Debug, Deserialize)]
pub struct ExecutorDocumentQuery {
    pub part: Option<usize>,
}

#[derive(Debug, Serialize)]
pub struct ExecutorDocumentResponse {
    pub succeeded: bool,
    pub text: String,
}

pub async fn handler<R: FileReaders + 'static>(
    ExecutorDocumentPath { id }: ExecutorDocumentPath,
    State(state): State<DocumentsState<R>>,
    Query(query): Query<ExecutorDocumentQuery>,
    headers: HeaderMap,
) -> Result<Json<ExecutorDocumentResponse>, ApiError> {
    let token = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or_else(|| ApiError::Unauthorized("no task token presented".into()))?;
    let grant = state
        .usecase
        .usable_task_grant(token)
        .await?
        .ok_or_else(|| ApiError::Unauthorized("unknown or expired task token".into()))?;
    let permit = Arc::clone(&state.permits)
        .acquire_owned()
        .await
        .map_err(|_| ApiError::Internal("the reading queue is closed".into()))?;
    let part = query.part.unwrap_or(1);
    let reading = tokio::spawn(async move {
        let _permit = permit;
        state
            .usecase
            .read_run_document(&grant, id, part, state.readers.as_ref())
            .await
    });
    let answer = reading
        .await
        .map_err(|_| ApiError::Internal("the reading stopped before its end".into()))??;
    Ok(Json(ExecutorDocumentResponse {
        succeeded: answer.succeeded,
        text: answer.text,
    }))
}
