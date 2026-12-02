use anyhow::Context;
use axum::http::Request;
use clap::Parser;
use matos_args::Policies;
use matos_auth::{AcceptedClients, FerrisKeyVerifier};
use matos_core::{MatosUseCase, infrastructure::postgres};
use matos_mcp_kanban::{config::Args, router};
use tokio::net::TcpListener;
use tower_http::trace::{DefaultOnResponse, TraceLayer};
use tracing::Level;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let args = Args::parse();
    let _telemetry = matos_telemetry::init("matos-mcp-kanban", &args.log, &args.observability)?;

    let pool = postgres::connect(&args.database.url, args.database.max_connections)
        .await
        .context("connecting to postgres")?;
    let usecase = match args.authz.policies().map_err(anyhow::Error::msg)? {
        Policies::Authzen {
            client_id,
            client_secret,
        } => MatosUseCase::with_policies(pool, client_id, client_secret),
        Policies::AllowAll => MatosUseCase::allowing_everything(pool),
    };
    let verifier = FerrisKeyVerifier::with_audience(
        AcceptedClients::new(args.accepted_agents).with_agent_clients(),
        args.audience,
    );
    let app = router(usecase, verifier, args.public_url).layer(
        TraceLayer::new_for_http()
            .make_span_with(|request: &Request<_>| {
                let span = tracing::info_span!(
                    "request",
                    otel.name = %format!("{} {}", request.method(), request.uri().path()),
                    otel.kind = "server",
                    http.request.method = %request.method(),
                    url.path = %request.uri().path(),
                );
                if let Some(traceparent) = request
                    .headers()
                    .get("traceparent")
                    .and_then(|value| value.to_str().ok())
                {
                    matos_telemetry::adopt_traceparent(&span, traceparent);
                }
                span
            })
            .on_response(DefaultOnResponse::new().level(Level::INFO)),
    );

    let addr = format!("{}:{}", args.host, args.port);
    let listener = TcpListener::bind(&addr)
        .await
        .with_context(|| format!("binding {addr}"))?;
    tracing::info!(%addr, "mcp-kanban listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(matos_telemetry::shutdown_signal())
        .await?;
    Ok(())
}
