use anyhow::Context;
use axum::{Json, Router, http::HeaderValue, middleware, routing::get};
use matos_analytics::Analytics;
use matos_core::{
    domain::{
        agent::SecretToken, conversation::turn::CaptainRuntime, delegation::ports::TokenExchanger,
        document::ports::DocumentReaderFactory, provider::ports::ModelCatalog,
        routing::ports::TaskRouter, transcription::ports::TranscriberFactory,
    },
    infrastructure::notification::SlackInteractivity,
};
use matos_handlers::{
    AppState,
    auth::{LocalUser, authenticate, authenticate_locally},
    auth_config::{self, AuthConfig},
    health,
    idempotency::idempotency,
    version::{self, CLIENT_VERSION_HEADER},
};
use matos_handlers_cards::routing::TaskRouting;
use matos_handlers_conversations::ConversationsState;
use matos_handlers_integrations::GithubIntegration;
use matos_integrations::{HttpConnector, McpHttp};
use tower_http::{
    cors::{AllowHeaders, AllowMethods, CorsLayer},
    trace::{DefaultOnResponse, TraceLayer},
};
use tracing::Level;
use utoipa::OpenApi;
use utoipa_scalar::{Scalar, Servable};

use crate::openapi::ApiDoc;

pub struct CaptainAdapters<R, X> {
    pub runtime: R,
    pub exchanger: Option<X>,
}

pub struct IntakeAdapters<T, D> {
    pub transcribers: T,
    pub document_readers: D,
}

pub struct IntegrationAdapters {
    pub connector: HttpConnector,
}

pub struct McpAdapters {
    pub http: McpHttp,
    pub console_url: Option<String>,
}

pub struct SourceAdapters {
    /// The API's public URL, which the webhook URLs start with.
    pub public_api_url: Option<String>,
}

pub struct GithubHookAdapters {
    /// `GITHUB_WEBHOOK_SECRET`, tried after the secret of the App that sent the
    /// delivery. With neither, the GitHub webhook answers 404.
    pub secret: Option<SecretToken>,
}

pub struct AttachmentAdapters {
    pub hard_max_bytes: u64,
}

pub struct Adapters<T, D, R, X, Q> {
    /// `None` when the Slack App is not configured: its hook answers 404.
    pub slack: Option<SlackInteractivity>,
    pub intake: IntakeAdapters<T, D>,
    pub captain: CaptainAdapters<R, X>,
    pub router: Q,
    pub integrations: IntegrationAdapters,
    pub mcp: McpAdapters,
    pub sources: SourceAdapters,
    pub github_hook: GithubHookAdapters,
    pub attachments: AttachmentAdapters,
}

/// How requests are signed in: the local user's when the API runs without
/// sign-in, and the realtime gateway that matches.
pub struct SignIn {
    pub local_user: Option<LocalUser>,
    pub realtime: Router<AppState>,
    pub auth_config: Option<AuthConfig>,
}

pub fn router<
    A: Analytics + 'static,
    C: ModelCatalog + 'static,
    T: TranscriberFactory + Clone + 'static,
    D: DocumentReaderFactory + Clone + 'static,
    R: CaptainRuntime + 'static,
    X: TokenExchanger + 'static,
    Q: TaskRouter + 'static,
>(
    state: AppState,
    sign_in: SignIn,
    analytics: A,
    catalog: C,
    adapters: Adapters<T, D, R, X, Q>,
    github: GithubIntegration,
    allowed_origins: &[String],
) -> anyhow::Result<Router> {
    let origins = allowed_origins
        .iter()
        .map(|origin| {
            HeaderValue::from_str(origin)
                .with_context(|| format!("invalid allowed origin {origin}"))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;

    let github_hook =
        matos_handlers_cards::hooks_router(github.apps.clone(), adapters.github_hook.secret);
    let github_apps = github.apps.clone();
    let file_readers = (
        adapters.intake.document_readers.clone(),
        adapters.intake.transcribers.clone(),
    );
    let executor_documents =
        matos_handlers_transcriptions::executor_router(state.usecase.clone(), file_readers.clone());
    let protected = Router::new()
        .merge(matos_handlers_identity::router())
        .merge(matos_handlers_runs::router())
        .merge(matos_handlers_cards::router(
            github.apps.clone(),
            TaskRouting::new(adapters.router, matos_runtime_rig::price_book()),
        ))
        .merge(matos_handlers_clients::router())
        .merge(matos_handlers_team::router())
        .merge(matos_handlers_skills::router())
        .merge(matos_handlers_approvals::router(github.apps.clone()))
        .merge(matos_handlers_audit::router())
        .merge(matos_handlers_inbox::router())
        .merge(matos_handlers_artifacts::router())
        .merge(matos_handlers_attachments::router(
            adapters.attachments.hard_max_bytes,
        ))
        .merge(matos_handlers_sources::router(
            adapters.sources.public_api_url.clone(),
        ))
        .merge(matos_handlers_routines::router(
            adapters.sources.public_api_url,
        ))
        .merge(matos_handlers_analytics::router(analytics))
        .merge(matos_handlers_providers::router(
            state.usecase.clone(),
            catalog,
        ))
        .merge(matos_handlers_transcriptions::router(
            state.usecase.clone(),
            adapters.intake.transcribers,
            adapters.intake.document_readers,
        ))
        .merge(matos_handlers_conversations::router(
            ConversationsState::new(
                state.usecase.clone(),
                adapters.captain.runtime,
                github.apps.clone(),
                adapters.captain.exchanger,
                matos_runtime_rig::price_book(),
                file_readers,
            ),
        ))
        .merge(matos_handlers_integrations::router(
            state.usecase.clone(),
            github,
            adapters.integrations.connector,
        ))
        .merge(matos_handlers_mcp::router(
            state.usecase.clone(),
            adapters.mcp.http,
            adapters.mcp.console_url,
        ));
    let SignIn {
        local_user,
        realtime,
        auth_config,
    } = sign_in;
    let protected =
        protected.route_layer(middleware::from_fn_with_state(state.clone(), idempotency));
    let protected = match local_user {
        Some(user) => {
            protected.route_layer(middleware::from_fn_with_state(user, authenticate_locally))
        }
        None => protected.route_layer(middleware::from_fn_with_state(state.clone(), authenticate)),
    };

    let public = match auth_config {
        Some(config) => auth_config::router(config),
        None => Router::new(),
    };

    Ok(Router::new()
        .merge(protected)
        .merge(public)
        .merge(health::router())
        .merge(version::router(API_VERSION))
        .merge(matos_handlers_sources::hooks_router())
        .merge(matos_handlers_routines::hooks_router())
        .merge(github_hook)
        .merge(executor_documents)
        .merge(matos_handlers_approvals::slack_router(
            github_apps,
            adapters.slack,
        ))
        .merge(realtime)
        .route(
            "/api-docs/openapi.json",
            get(|| async { Json(ApiDoc::openapi()) }),
        )
        .merge(Scalar::with_url("/docs", ApiDoc::openapi()))
        .layer(
            CorsLayer::new()
                .allow_origin(origins)
                .allow_methods(AllowMethods::mirror_request())
                .allow_headers(AllowHeaders::mirror_request()),
        )
        .layer(
            TraceLayer::new_for_http()
                .make_span_with(redacted_span)
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        .layer(axum::middleware::from_fn(matos_telemetry::http_metrics))
        .layer(middleware::from_fn_with_state(
            API_VERSION,
            version::version_header,
        ))
        .with_state(state))
}

const API_VERSION: &str = env!("CARGO_PKG_VERSION");

const SOURCE_HOOK_PREFIX: &str = "/hooks/sources/";

fn redacted_path(path: &str) -> &str {
    if path.starts_with(SOURCE_HOOK_PREFIX) {
        "/hooks/sources/[redacted]"
    } else if path.starts_with(matos_handlers_routines::HOOK_PREFIX) {
        "/hooks/routines/[redacted]"
    } else {
        path
    }
}

fn redacted_span<B>(request: &axum::http::Request<B>) -> tracing::Span {
    tracing::info_span!(
        "request",
        method = %request.method(),
        uri = %redacted_path(request.uri().path()),
        version = ?request.version(),
        client_version = request
            .headers()
            .get(CLIENT_VERSION_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or("-"),
    )
}

#[cfg(test)]
mod redaction_tests {
    use super::redacted_path;

    #[test]
    fn hook_tokens_are_not_logged() {
        assert_eq!(
            redacted_path("/hooks/sources/src_secret"),
            "/hooks/sources/[redacted]"
        );
        assert_eq!(
            redacted_path("/hooks/routines/rtn_secret"),
            "/hooks/routines/[redacted]"
        );
        assert_eq!(redacted_path("/api/v1/cards"), "/api/v1/cards");
    }
}
