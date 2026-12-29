use std::{sync::Arc, time::Duration};

use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, Method, StatusCode, header},
    response::{IntoResponse, Response},
};
use matos_core::domain::attachment::AttachmentId;

use crate::{auth, credentials::Credentials, error::ProxyError, forward, proxy::Proxy};

const CLASS: &str = "documents";
const TIMEOUT: Duration = Duration::from_secs(330);
const PART: &str = "part";

pub async fn handle<C: Credentials>(
    State(proxy): State<Arc<Proxy<C>>>,
    method: Method,
    Path(id): Path<AttachmentId>,
    Query(query): Query<Vec<(String, String)>>,
    headers: HeaderMap,
) -> Response {
    match run(&proxy, &method, id, &query, &headers).await {
        Ok(response) => response,
        Err(error) => {
            error.log(&method, CLASS);
            error.into_response()
        }
    }
}

async fn run<C: Credentials>(
    proxy: &Proxy<C>,
    method: &Method,
    id: AttachmentId,
    query: &[(String, String)],
    headers: &HeaderMap,
) -> Result<Response, ProxyError> {
    let token = auth::api_token(headers).ok_or(ProxyError::Unauthorized {
        reason: "no token presented",
    })?;
    let grant = proxy.authenticate(token).await?;
    let run_id = grant.run_id;
    let Some(base) = proxy.config.api_base.as_deref() else {
        return Ok((
            StatusCode::SERVICE_UNAVAILABLE,
            "document reading is not configured",
        )
            .into_response());
    };
    if method != Method::GET {
        return Err(ProxyError::bad_request(run_id, "only GET is allowed"));
    }
    let part: usize = match query.iter().find(|(name, _)| name == PART) {
        Some((_, part)) => part
            .parse()
            .map_err(|_| ProxyError::bad_request(run_id, "the part is not a number"))?,
        None => 1,
    };
    if !grant.opens_attachment(id) {
        return Err(ProxyError::forbidden(
            run_id,
            "the document is not one of the run's attachments",
        ));
    }
    let _permit = proxy.acquire(run_id)?;
    let upstream = proxy
        .http
        .get(format!("{base}/executor/documents/{id}?{PART}={part}"))
        .bearer_auth(token)
        .timeout(TIMEOUT)
        .send()
        .await
        .map_err(|error| ProxyError::Upstream(error.without_url().to_string()))?;
    Ok(forward::relay_bounded(
        upstream,
        &[header::CONTENT_TYPE, header::CONTENT_LENGTH],
    ))
}
