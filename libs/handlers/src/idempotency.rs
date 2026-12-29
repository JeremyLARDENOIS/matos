use axum::{
    body::{Body, to_bytes},
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header::CONTENT_TYPE},
    middleware::Next,
    response::Response,
};
use chrono::Utc;
use matos_common::CoreError;
use matos_core::domain::receipt::{
    Claim, IdempotencyKey, ReceiptScope, RequestFingerprint, STORED_BODY_MAX_BYTES, StoredResponse,
};

use crate::{ApiError, AppState, Caller};

const KEY_HEADER: &str = "idempotency-key";
const REPLAYED_HEADER: &str = "idempotent-replayed";
const REQUEST_BODY_MAX_BYTES: usize = 1024 * 1024;
const EVENT_STREAM: &str = "text/event-stream";

fn rejected(status: StatusCode, code: &'static str, message: &str) -> ApiError {
    ApiError::Coded {
        status,
        code,
        message: message.to_owned(),
    }
}

fn requested_key(headers: &HeaderMap) -> Result<Option<IdempotencyKey>, ApiError> {
    let Some(value) = headers.get(KEY_HEADER) else {
        return Ok(None);
    };
    value
        .to_str()
        .map_err(|_| CoreError::Invalid("an idempotency key only holds visible ASCII".to_owned()))
        .and_then(IdempotencyKey::try_from)
        .map(Some)
        .map_err(|error| {
            rejected(
                StatusCode::BAD_REQUEST,
                "invalid_idempotency_key",
                &error.to_string(),
            )
        })
}

fn replayed(stored: StoredResponse) -> Response {
    let mut response = Response::new(Body::from(stored.body));
    *response.status_mut() =
        StatusCode::from_u16(stored.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    if let Some(content_type) = stored
        .content_type
        .and_then(|value| HeaderValue::from_str(&value).ok())
    {
        response.headers_mut().insert(CONTENT_TYPE, content_type);
    }
    response.headers_mut().insert(
        HeaderName::from_static(REPLAYED_HEADER),
        HeaderValue::from_static("true"),
    );
    response
}

fn is_event_stream(headers: &HeaderMap) -> bool {
    headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with(EVENT_STREAM))
}

/// Makes a mutating request with an `Idempotency-Key` happen once: the first
/// response is stored under the key and replayed to every repeat. Runs after
/// authentication, because the key belongs to the caller. A 5xx response is
/// never stored; an event stream is passed through and only its status is.
pub async fn idempotency(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    if matches!(
        *request.method(),
        Method::GET | Method::HEAD | Method::OPTIONS
    ) {
        return Ok(next.run(request).await);
    }
    let Some(key) = requested_key(request.headers())? else {
        return Ok(next.run(request).await);
    };
    let subject = request
        .extensions()
        .get::<Caller>()
        .map(Caller::subject)
        .ok_or_else(|| ApiError::Internal("idempotency ran before authentication".to_owned()))?;
    let scope = ReceiptScope {
        organization_id: subject.organization_id,
        subject: subject.id,
    };
    let (parts, body) = request.into_parts();
    let bytes = to_bytes(body, REQUEST_BODY_MAX_BYTES).await.map_err(|_| {
        rejected(
            StatusCode::PAYLOAD_TOO_LARGE,
            "idempotency_body_too_large",
            "a request with an idempotency key holds at most 1 MiB",
        )
    })?;
    let fingerprint = RequestFingerprint::of(
        parts.method.as_str(),
        parts
            .uri
            .path_and_query()
            .map_or_else(|| parts.uri.path(), |path| path.as_str()),
        &bytes,
    );
    let claim = state
        .usecase
        .claim_receipt(&scope, &key, &fingerprint, Utc::now())
        .await
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    match claim {
        Claim::Replay(stored) => Ok(replayed(stored)),
        Claim::InProgress => Err(rejected(
            StatusCode::CONFLICT,
            "idempotency_in_progress",
            "a request with this idempotency key is still running",
        )),
        Claim::Reused => Err(rejected(
            StatusCode::UNPROCESSABLE_ENTITY,
            "idempotency_key_reused",
            "this idempotency key was used for a different request",
        )),
        Claim::Started => {
            let response = next
                .run(Request::from_parts(parts, Body::from(bytes)))
                .await;
            store(&state, &scope, &key, response).await
        }
    }
}

async fn store(
    state: &AppState,
    scope: &ReceiptScope,
    key: &IdempotencyKey,
    response: Response,
) -> Result<Response, ApiError> {
    if response.status().is_server_error() {
        release(state, scope, key).await;
        return Ok(response);
    }
    let (parts, body) = response.into_parts();
    let content_type = parts
        .headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    if is_event_stream(&parts.headers) {
        let stored = StoredResponse {
            status: parts.status.as_u16(),
            content_type,
            body: Vec::new(),
        };
        complete(state, scope, key, &stored).await;
        return Ok(Response::from_parts(parts, body));
    }
    let Ok(bytes) = to_bytes(body, usize::MAX).await else {
        return Err(ApiError::Internal(
            "the response body could not be read".to_owned(),
        ));
    };
    let stored = StoredResponse {
        status: parts.status.as_u16(),
        content_type,
        body: if bytes.len() > STORED_BODY_MAX_BYTES {
            Vec::new()
        } else {
            bytes.to_vec()
        },
    };
    complete(state, scope, key, &stored).await;
    Ok(Response::from_parts(parts, Body::from(bytes)))
}

/// A receipt that cannot be completed stays in progress: the handler ran, so
/// a repeat must not run it again.
async fn complete(
    state: &AppState,
    scope: &ReceiptScope,
    key: &IdempotencyKey,
    stored: &StoredResponse,
) {
    if let Err(error) = state
        .usecase
        .complete_receipt(scope, key, stored, Utc::now())
        .await
    {
        tracing::warn!(%error, "an idempotency receipt could not be completed");
    }
}

async fn release(state: &AppState, scope: &ReceiptScope, key: &IdempotencyKey) {
    if let Err(error) = state.usecase.release_receipt(scope, key).await {
        tracing::warn!(%error, "an idempotency receipt could not be released");
    }
}
