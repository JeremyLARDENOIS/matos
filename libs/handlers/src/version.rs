use axum::{
    Extension, Json, Router,
    extract::{Request, State},
    http::{HeaderName, HeaderValue},
    middleware::Next,
    response::Response,
    routing::get,
};
use serde::Serialize;
use utoipa::ToSchema;

pub const TAG: &str = "version";

pub const VERSION_HEADER: HeaderName = HeaderName::from_static("x-matos-api-version");
pub const CLIENT_VERSION_HEADER: HeaderName = HeaderName::from_static("x-matos-client-version");

#[derive(Debug, Clone, Copy)]
pub struct ApiVersion(pub &'static str);

#[derive(Debug, Serialize, ToSchema)]
pub struct VersionResponse {
    pub version: String,
}

pub fn router<S>(version: &'static str) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/api/v1/version", get(handler))
        .layer(Extension(ApiVersion(version)))
}

#[utoipa::path(
    get,
    path = "/api/v1/version",
    operation_id = "getVersion",
    tag = TAG,
    responses((status = 200, description = "The version of the API, which needs no sign-in", body = VersionResponse))
)]
pub async fn handler(
    Extension(ApiVersion(version)): Extension<ApiVersion>,
) -> Json<VersionResponse> {
    Json(VersionResponse {
        version: version.to_owned(),
    })
}

pub async fn version_header(
    State(version): State<&'static str>,
    request: Request,
    next: Next,
) -> Response {
    let mut response = next.run(request).await;
    response
        .headers_mut()
        .insert(VERSION_HEADER, HeaderValue::from_static(version));
    response
}
