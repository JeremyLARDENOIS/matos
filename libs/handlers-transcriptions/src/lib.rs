pub mod create_transcription;
pub mod documents_state;
pub mod executor_document;
pub mod read_document;
pub mod state;

use axum::{Router, extract::DefaultBodyLimit};
use axum_extra::routing::RouterExt;
use matos_core::{
    MatosUseCase,
    domain::{
        attachment::ports::FileReaders,
        document::{MAX_PDF_BYTES, ports::DocumentReaderFactory},
        transcription::{MAX_AUDIO_BYTES, ports::TranscriberFactory},
    },
};

use crate::{documents_state::DocumentsState, state::TranscriptionsState};

pub const TAG: &str = "transcriptions";

pub const MAX_CONCURRENT_UPLOADS: usize = 4;

const MAX_CONCURRENT_EXECUTOR_READINGS: usize = 2;

pub fn busy(message: &str) -> matos_handlers::ApiError {
    matos_handlers::ApiError::Busy(message.to_owned())
}

pub const MULTIPART_OVERHEAD: usize = 64 * 1024;

pub fn router<S, F, R>(usecase: MatosUseCase, factory: F, readers: R) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    F: TranscriberFactory + 'static,
    R: DocumentReaderFactory + 'static,
{
    let transcriptions = Router::<TranscriptionsState<F>>::new()
        .typed_post(create_transcription::handler::<F>)
        .layer(DefaultBodyLimit::max(MAX_AUDIO_BYTES + MULTIPART_OVERHEAD))
        .with_state(TranscriptionsState::new(usecase.clone(), factory));
    let documents = Router::<DocumentsState<R>>::new()
        .typed_post(read_document::handler::<R>)
        .layer(DefaultBodyLimit::max(MAX_PDF_BYTES + MULTIPART_OVERHEAD))
        .with_state(DocumentsState::new(
            usecase,
            readers,
            MAX_CONCURRENT_UPLOADS,
        ));
    transcriptions.merge(documents)
}

pub fn executor_router<S, R>(usecase: MatosUseCase, readers: R) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
    R: FileReaders + 'static,
{
    Router::<DocumentsState<R>>::new()
        .typed_get(executor_document::handler::<R>)
        .with_state(DocumentsState::new(
            usecase,
            readers,
            MAX_CONCURRENT_EXECUTOR_READINGS,
        ))
}
