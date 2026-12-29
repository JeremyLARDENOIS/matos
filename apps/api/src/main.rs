mod catalog;
mod openapi;
mod router;
mod runner;

use anyhow::Context;
use clap::Parser;
use matos_analytics::{AnalyticsArgs, DataFusionAnalytics, Dataset};
use matos_args::{
    AgentExecutor, AgentExecutorArgs, AttachmentArgs, AuthArgs, AuthProvider, AuthzArgs,
    DatabaseArgs, DelegationArgs, EventBus, EventBusArgs, GithubArgs, IntegrationsArgs, LogArgs,
    ObservabilityArgs, Policies, RunnerIntegrationMode, RunnerReview, SecretsArgs, ServerArgs,
    SlackArgs,
};
use matos_auth::{AcceptedClients, ExchangeArgs, FerrisKeyTokenExchange, FerrisKeyVerifier};
use matos_bus_iggy::{IggyArgs, runner::RunnerJobs};
use matos_core::{
    MatosUseCase,
    domain::{
        agent::SecretToken,
        conversation::CAPTAIN_AGENT,
        runner::RunnerSettings,
        session::{IntegrationMode, review::ReviewSettings},
    },
    infrastructure::{
        attachment::{AttachmentStorage, S3AttachmentStore, S3Config},
        crypto::SecretCipher,
        notification::SlackInteractivity,
        postgres,
    },
};
use matos_github::{GithubApps, GithubBases};
use matos_handlers::{
    AppState, Delegation, RunnerHandle, Runners, auth::LocalUser, auth_config::AuthConfig,
};
use matos_handlers_integrations::{GithubIntegration, signer::StateSigner};
use matos_handlers_realtime::{Gateway, Hub, StreamHub, auth::LocalSessions, consumer, run_stream};
use matos_integrations::{HttpConnector, McpHttp, NetworkPolicy};
use matos_runtime_rig::{LlmArgs, RigCaptain, RigRouter};
use std::sync::Arc;
use tokio::net::TcpListener;

const REALTIME_BACKLOG: usize = 256;
const RUN_STREAM_BACKLOG: usize = 1024;

#[derive(Debug, Parser)]
#[command(name = "matos-api", version)]
struct Args {
    #[command(flatten)]
    server: ServerArgs,
    #[command(flatten)]
    database: DatabaseArgs,
    #[command(flatten)]
    auth: AuthArgs,
    #[command(flatten)]
    exchange: ExchangeArgs,
    #[command(flatten)]
    authz: AuthzArgs,
    #[command(flatten)]
    delegation: DelegationArgs,
    #[command(flatten)]
    llm: LlmArgs,
    #[command(flatten)]
    secrets: SecretsArgs,
    #[command(flatten)]
    attachments: AttachmentArgs,
    #[command(flatten)]
    github: GithubArgs,
    #[command(flatten)]
    integrations: IntegrationsArgs,
    #[arg(id = "console_url", long = "console-url", env = "CONSOLE_URL")]
    console_url: Option<String>,
    /// The API's public URL, e.g. https://api.example.com: webhook URLs start with it.
    /// Unset, they follow the request's X-Forwarded-* or Host headers.
    #[arg(id = "public_api_url", long = "public-api-url", env = "PUBLIC_API_URL")]
    public_api_url: Option<String>,
    #[command(flatten)]
    slack: SlackArgs,
    #[command(flatten)]
    event_bus: EventBusArgs,
    #[command(flatten)]
    iggy: IggyArgs,
    #[command(flatten)]
    executor: AgentExecutorArgs,
    #[command(flatten)]
    analytics: AnalyticsArgs,
    #[command(flatten)]
    log: LogArgs,
    #[command(flatten)]
    observability: ObservabilityArgs,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() == Some("openapi") {
        println!(
            "{}",
            openapi::document().context("serializing the OpenAPI document")?
        );
        return Ok(());
    }
    dotenvy::dotenv().ok();
    let args = Args::parse();
    let _telemetry = matos_telemetry::init("matos-api", &args.log, &args.observability)?;
    // Checked before anything connects: a missing audience refuses to start.
    let verifier = verifier(&args.auth)?;

    let pool = postgres::connect(&args.database.url, args.database.max_connections)
        .await
        .context("connecting to postgres")?;
    let mut usecase = match args.authz.policies().map_err(anyhow::Error::msg)? {
        Policies::Authzen {
            client_id,
            client_secret,
        } => MatosUseCase::with_policies(pool.clone(), client_id, client_secret),
        Policies::AllowAll => MatosUseCase::allowing_everything(pool.clone()),
    };
    match &args.secrets.key {
        Some(key) => {
            usecase = usecase.with_secrets_cipher(
                SecretCipher::from_base64(key).context("SECRETS_KEY is unusable")?,
            );
        }
        None => tracing::warn!(
            "SECRETS_KEY is unset: provider API keys and MCP connections cannot be stored; runs use the worker's default endpoint"
        ),
    }
    match args.attachments.s3().map_err(anyhow::Error::msg)? {
        Some(s3) => {
            let store = S3AttachmentStore::new(&S3Config {
                endpoint: s3.endpoint,
                bucket: s3.bucket,
                access_key: s3.access_key,
                secret_key: s3.secret_key,
                region: s3.region,
            })
            .context("building the attachment storage client")?;
            usecase = usecase.with_attachments(
                AttachmentStorage::S3(store),
                args.attachments.hard_max_bytes,
            );
        }
        None => tracing::warn!("S3_* is unset: attachments cannot be uploaded"),
    }
    let delegation = match (&args.delegation.key, &args.exchange.client_id) {
        (Some(key), Some(_)) => {
            usecase = usecase.with_cipher(SecretCipher::from_base64(key)?);
            Some(Delegation {
                exchanger: args.exchange.exchanger()?,
                agents: args.delegation.agents.clone(),
            })
        }
        _ => {
            tracing::warn!(
                "DELEGATION_KEY or EXCHANGE_CLIENT_ID unset: runs are queued without delegation and cannot write cards"
            );
            None
        }
    };
    let captain_exchanger = match &args.exchange.client_id {
        Some(_) => {
            let exchanger = args.exchange.exchanger()?;
            ensure_captain_credentials(&exchanger)?;
            Some(exchanger)
        }
        None => {
            tracing::warn!("EXCHANGE_CLIENT_ID is unset: the Captain cannot act for anyone");
            None
        }
    };
    let github = github_integration(
        &args.github,
        args.console_url.clone(),
        args.public_api_url.as_deref(),
        args.secrets.key.as_deref(),
        usecase.clone(),
    )?;
    let slack = slack_interactivity(&args.slack)?;
    let connector = integrations_connector(&args.integrations)?;
    let mcp_http = McpHttp::new(network_policy(&args.integrations))
        .context("building the MCP connectors client")?;
    let sign_in = args.auth.provider;
    let auth_config = args
        .auth
        .audience()
        .map_err(anyhow::Error::msg)?
        .map(|audience| AuthConfig {
            client_id: args.auth.cli_client_id.clone(),
            resource: audience.to_owned(),
        });
    let state = AppState {
        usecase,
        verifier,
        delegation,
    };
    let local_user = match sign_in {
        AuthProvider::Oidc => None,
        AuthProvider::Disabled => {
            let organization = state
                .usecase
                .ensure_local_organization()
                .await
                .context("creating the local organization")?;
            tracing::warn!(
                "AUTH_PROVIDER=none: no sign-in, every request is the local user's, an administrator; keep the API on loopback"
            );
            Some(LocalUser::new(organization))
        }
    };
    let (stop, stopped) = tokio::sync::watch::channel(false);
    tokio::spawn(async move {
        matos_telemetry::shutdown_signal().await;
        let _ = stop.send(true);
    });
    let runners = match args.executor.executor {
        AgentExecutor::Kubernetes => None,
        AgentExecutor::Runner => {
            let jobs = RunnerJobs::connect(&args.iggy)
                .await
                .context("connecting to iggy for the runners")?;
            tracing::info!("AGENT_EXECUTOR=runner: repository work goes to the runners");
            Some(Arc::new(Runners {
                jobs,
                settings: runner_settings(&args.executor),
            }))
        }
    };
    let runner_consumer = match &runners {
        Some(runners) => {
            let events = runners
                .jobs
                .events(runner::CONSUMER_GROUP)
                .await
                .context("subscribing to the runners' events")?;
            Some(runner::spawn_until(
                state.usecase.clone(),
                Arc::clone(runners),
                events,
                stopped_signal(stopped.clone()),
            ))
        }
        None => None,
    };
    let hub = Hub::new(REALTIME_BACKLOG);
    let realtime_consumer = match args.event_bus.bus {
        EventBus::Iggy => Some(consumer::spawn_until(
            args.iggy,
            hub.clone(),
            stopped_signal(stopped.clone()),
        )),
        EventBus::Disabled => {
            tracing::warn!(
                "EVENT_BUS=none: the console gets no live card or run updates from the other services; an agent's text still streams"
            );
            None
        }
    };
    let stream = StreamHub::new(RUN_STREAM_BACKLOG);
    let run_stream_listener =
        run_stream::spawn_until(pool, stream.clone(), stopped_signal(stopped.clone()));
    let realtime: axum::Router<AppState> = match &local_user {
        None => matos_handlers_realtime::router(Gateway::new(state.clone(), hub, stream)),
        Some(user) => matos_handlers_realtime::router(Gateway::new(
            LocalSessions::new(state.clone(), user.clone()),
            hub,
            stream,
        )),
    };
    let analytics = DataFusionAnalytics::new(Dataset::parse(
        &args.analytics.uri,
        args.attachments.s3().map_err(anyhow::Error::msg)?.as_ref(),
    )?);
    let app = router::router(
        state,
        router::SignIn {
            local_user,
            realtime,
            auth_config,
        },
        analytics,
        catalog::build()?,
        router::Adapters {
            slack,
            intake: router::IntakeAdapters {
                transcribers: catalog::build_transcribers()?,
                document_readers: catalog::build_document_readers()?,
            },
            captain: router::CaptainAdapters {
                runtime: RigCaptain::new(&args.llm).context("building the Captain runtime")?,
                exchanger: captain_exchanger,
            },
            router: RigRouter::new(&args.llm).context("building the Routeur")?,
            integrations: router::IntegrationAdapters { connector },
            mcp: router::McpAdapters {
                http: mcp_http,
                console_url: args.console_url.clone(),
            },
            sources: router::SourceAdapters {
                public_api_url: args.public_api_url.clone(),
            },
            github_hook: router::GithubHookAdapters {
                secret: github_webhook_secret(&args.github),
            },
            attachments: router::AttachmentAdapters {
                hard_max_bytes: args.attachments.hard_max_bytes,
            },
        },
        github,
        &args.server.allowed_origins,
    )?;

    let app = match runners {
        Some(runners) => app.layer(axum::Extension(RunnerHandle(runners))),
        None => app,
    };

    let addr = format!("{}:{}", args.server.host(sign_in), args.server.port);
    let listener = TcpListener::bind(&addr)
        .await
        .with_context(|| format!("binding {addr}"))?;
    tracing::info!(%addr, "api listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(stopped_signal(stopped))
        .await?;
    if let Some(consumer) = realtime_consumer
        && let Err(error) = consumer.await
    {
        tracing::error!(%error, "the realtime consumer did not stop cleanly");
    }
    if let Some(consumer) = runner_consumer
        && let Err(error) = consumer.await
    {
        tracing::error!(%error, "the runner events consumer did not stop cleanly");
    }
    if let Err(error) = run_stream_listener.await {
        tracing::error!(%error, "the run stream listener did not stop cleanly");
    }
    Ok(())
}

/// One shutdown signal shared by the HTTP server and the realtime consumer, so
/// the consumer deletes its Iggy groups before the process exits.
async fn stopped_signal(mut stopped: tokio::sync::watch::Receiver<bool>) {
    let _ = stopped.wait_for(|stop| *stop).await;
}

fn runner_settings(args: &AgentExecutorArgs) -> RunnerSettings {
    RunnerSettings {
        git_url_template: args.git_url_template.clone(),
        default_base_branch: args.default_base_branch.clone(),
        deadline_secs: args.turn_deadline_secs,
        push: args.push,
        integration_mode: match args.integration_mode {
            RunnerIntegrationMode::PullRequest => IntegrationMode::PullRequest,
            RunnerIntegrationMode::Direct => IntegrationMode::Direct,
        },
        target_branch: args.target_branch.clone(),
        review: ReviewSettings {
            enabled: args.review == RunnerReview::On,
            rounds: args.review_rounds,
            allow_same_harness: args.review_allow_same_harness,
        },
    }
}

fn github_integration(
    args: &GithubArgs,
    console_url: Option<String>,
    public_api_url: Option<&str>,
    secrets_key: Option<&str>,
    usecase: MatosUseCase,
) -> anyhow::Result<GithubIntegration> {
    let apps = GithubApps::new(
        usecase,
        GithubBases {
            api_base: args.api_base.clone(),
            web_base: args.web_base.clone(),
        },
    )
    .context("building the GitHub client")?;
    let signer = secrets_key
        .map(StateSigner::from_base64)
        .transpose()
        .context("SECRETS_KEY is unusable")?;
    if signer.is_none() {
        tracing::warn!("SECRETS_KEY is unset: organizations cannot create their GitHub App");
    }
    if console_url.is_none() {
        tracing::warn!("CONSOLE_URL is unset: organizations cannot create their GitHub App");
    }
    if public_api_url.is_none() {
        tracing::warn!(
            "PUBLIC_API_URL is unset: a new GitHub App is not subscribed to the webhook"
        );
    }
    Ok(GithubIntegration {
        apps: Arc::new(apps),
        signer,
        console_url,
        webhook_url: public_api_url
            .map(|base| format!("{}/api/v1/github/webhook", base.trim_end_matches('/'))),
    })
}

fn github_webhook_secret(args: &GithubArgs) -> Option<SecretToken> {
    if args.webhook_secret.is_none() {
        tracing::warn!(
            "GITHUB_WEBHOOK_SECRET is unset: only the Apps created with a webhook deliver their events"
        );
    }
    args.webhook_secret.as_deref().map(SecretToken::new)
}

fn slack_interactivity(args: &SlackArgs) -> anyhow::Result<Option<SlackInteractivity>> {
    match args.slack().map_err(anyhow::Error::msg)? {
        Some(slack) => Ok(Some(
            SlackInteractivity::new(SecretToken::new(slack.signing_secret))
                .context("building the Slack interactivity")?,
        )),
        None => {
            tracing::info!("NOTIFY_SLACK_* is unset: the Slack interactions endpoint answers 404");
            Ok(None)
        }
    }
}

fn integrations_connector(args: &IntegrationsArgs) -> anyhow::Result<HttpConnector> {
    if args.allow_insecure_http {
        tracing::warn!(
            "INTEGRATIONS_ALLOW_INSECURE_HTTP is on: instances may be reached over plain http"
        );
    }
    if args.allow_private_networks {
        tracing::warn!(
            "INTEGRATIONS_ALLOW_PRIVATE_NETWORKS is on: instances may be reached on private, loopback and link-local addresses"
        );
    }
    HttpConnector::new(network_policy(args)).context("building the integrations connector")
}

fn network_policy(args: &IntegrationsArgs) -> NetworkPolicy {
    NetworkPolicy {
        allow_insecure_http: args.allow_insecure_http,
        allow_private_networks: args.allow_private_networks,
    }
}

fn ensure_captain_credentials(exchanger: &FerrisKeyTokenExchange) -> anyhow::Result<()> {
    anyhow::ensure!(
        exchanger.has_agent(CAPTAIN_AGENT),
        "the chat is enabled (EXCHANGE_CLIENT_ID is set) but AGENT_CREDENTIALS has no entry for {CAPTAIN_AGENT}: add `{CAPTAIN_AGENT}=<client secret>`, the bootstrap script prints it"
    );
    Ok(())
}

/// Without sign-in the verifier is never asked, so it needs no audience.
fn verifier(auth: &AuthArgs) -> anyhow::Result<FerrisKeyVerifier> {
    let accepted = AcceptedClients::new(auth.accepted_clients.clone());
    Ok(match auth.audience().map_err(anyhow::Error::msg)? {
        Some(audience) => FerrisKeyVerifier::with_audience(accepted, audience),
        None => FerrisKeyVerifier::new(accepted),
    })
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;
    use matos_auth::{ClientCredentials, FerrisKeyTokenExchange};
    use matos_core::domain::{agent::SecretToken, conversation::CAPTAIN_AGENT};

    use super::Args;

    #[test]
    fn the_command_line_definition_is_valid() {
        Args::command().debug_assert();
    }

    #[test]
    fn startup_refuses_a_chat_without_captain_credentials() {
        let credentials = |id: &str| ClientCredentials {
            client_id: id.to_owned(),
            client_secret: SecretToken::new("s"),
        };
        let writer_only =
            FerrisKeyTokenExchange::new(None, vec![credentials("matos-agent-writer")], "mcp");
        let both = FerrisKeyTokenExchange::new(
            None,
            vec![
                credentials("matos-agent-writer"),
                credentials(CAPTAIN_AGENT),
            ],
            "mcp",
        );

        let refused = super::ensure_captain_credentials(&writer_only).unwrap_err();

        assert!(refused.to_string().contains("matos-agent-captain"));
        assert!(refused.to_string().contains("AGENT_CREDENTIALS"));
        assert!(super::ensure_captain_credentials(&both).is_ok());
    }
}
