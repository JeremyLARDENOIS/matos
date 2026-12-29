use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use reqwest::Url;

use crate::{auth, credentials::Credentials, error::ProxyError, forward, proxy::Proxy, registry};

const CLASS: &str = "attachments";
const PREFIX: &str = "/attachments/";
const KEPT_RESPONSE: [header::HeaderName; 7] = [
    header::CONTENT_TYPE,
    header::CONTENT_LENGTH,
    header::CONTENT_DISPOSITION,
    header::CONTENT_RANGE,
    header::ACCEPT_RANGES,
    header::ETAG,
    header::LAST_MODIFIED,
];

pub fn origin_of(endpoint: &str) -> Option<String> {
    let url = Url::parse(endpoint).ok()?;
    matches!(url.scheme(), "http" | "https")
        .then(|| url.origin().ascii_serialization())
        .filter(|origin| origin != "null")
}

pub async fn handle<C: Credentials>(
    State(proxy): State<Arc<Proxy<C>>>,
    method: Method,
    Path(path): Path<String>,
    uri: Uri,
    headers: HeaderMap,
) -> Response {
    match run(&proxy, &method, &path, &uri, &headers).await {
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
    decoded: &str,
    uri: &Uri,
    headers: &HeaderMap,
) -> Result<Response, ProxyError> {
    let token = auth::api_token(headers).ok_or(ProxyError::Unauthorized {
        reason: "no token presented",
    })?;
    let grant = proxy.authenticate(token).await?;
    let run_id = grant.run_id;
    let Some(base) = proxy.config.attachments_base.as_deref() else {
        return Ok((
            StatusCode::SERVICE_UNAVAILABLE,
            "attachments are not configured",
        )
            .into_response());
    };
    if method != Method::GET {
        return Err(ProxyError::bad_request(run_id, "only GET is allowed"));
    }
    let raw = uri
        .path()
        .strip_prefix(PREFIX)
        .filter(|_| registry::valid_path(decoded))
        .ok_or(ProxyError::bad_request(run_id, "the path is not allowed"))?;
    if !grant.attachment_paths.iter().any(|path| path == raw) {
        return Err(ProxyError::forbidden(
            run_id,
            "the file is not one of the run's attachments",
        ));
    }
    let query = uri.query().map(|q| format!("?{q}")).unwrap_or_default();
    let upstream = proxy
        .http
        .get(format!("{base}/{raw}{query}"))
        .headers(forward::copy_allowed(headers, &[header::RANGE]))
        .send()
        .await
        .map_err(|error| ProxyError::Upstream(error.without_url().to_string()))?;
    Ok(forward::relay_bounded(upstream, &KEPT_RESPONSE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_origin_of_the_s3_endpoint_is_allowed() {
        assert_eq!(
            origin_of("http://matos-rustfs.matos.svc:9000/some/prefix").as_deref(),
            Some("http://matos-rustfs.matos.svc:9000")
        );
        assert_eq!(
            origin_of("https://s3.example.test").as_deref(),
            Some("https://s3.example.test")
        );
        assert_eq!(origin_of(""), None);
        assert_eq!(origin_of("not a url"), None);
        assert_eq!(origin_of("file:///etc"), None);
    }
}
