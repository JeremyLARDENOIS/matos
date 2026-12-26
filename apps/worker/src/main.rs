mod approvals;
mod attachments;
mod budgets;
mod dispatch;
mod identities;
mod inbox;
mod indexer;
mod notifications;
mod orchestrator;
mod receipts;
mod scheduler;

use std::{num::NonZeroU16, sync::Arc, time::Duration};

use anyhow::Context;
use clap::Parser;
use matos_args::{
    AttachmentArgs, AuthzArgs, DatabaseArgs, DelegationArgs, ExecutorArgs, GithubArgs, HealthArgs,
    IntegrationsArgs, LogArgs, ObservabilityArgs, Policies, SecretsArgs, SlackArgs, SmtpArgs,
};
use matos_auth::{ExchangeArgs, ProvisionerArgs};
use matos_bus_iggy::{IggyArgs, IggyEventBus};
use matos_core::{
    AgentReaders, AgentTaskConfig, AgentTaskPipeline, ExecuteConfig, ExecutePipeline, Executor,
    InterventionConfig, InterventionPipeline, MatosUseCase, MeetingPipeline, PipelineConfig,
    domain::{
        agent::SecretToken,
        execution::ExecutorStatus,
        integration::intervention::INTERVENTION_DEADLINE,
        provider::ModelAssignments,
        run::step::Pricing,
        similarity::{DEFAULT_DEDUP_GRAY_FLOOR, DEFAULT_DEDUP_THRESHOLD},
    },
    infrastructure::{
        attachment::{AttachmentStorage, S3AttachmentStore, S3Config},
        crypto::SecretCipher,
        event::{OutboxRelay, OutboxRelayConfig},
        notification::{NotificationChannels, SlackBot, SmtpMailer},
        postgres,
    },
};
use matos_github::{GithubApps, GithubBases};
use matos_integrations::{HttpConnector, McpHttp, NetworkPolicy, WebPages};
use matos_runner_kube::{CacheConfig, KubeRunnerConfig, KubeTaskRunner};
use matos_runtime_rig::{
    EmbeddingArgs, LlmArgs, RigAgentRuntime, RigDocumentReaders, RigEmbedder, RigIntegrator,
    RigTranscribers, executor_prices, price_book,
};
use matos_vector_lancedb::LanceVectorStore;
use tokio::{net::TcpListener, sync::watch};

use crate::{
    approvals::ApprovalSweeper, attachments::AttachmentSweeper, budgets::BudgetSweeper,
    dispatch::Dispatcher, identities::IdentitySweeper, inbox::InboxProjector, indexer::CardIndexer,
    notifications::Notifier, orchestrator::Orchestrator, receipts::ReceiptSweeper,
    scheduler::RoutineScheduler,
};

#[derive(Debug, Parser)]
#[command(name = "matos-worker", version)]
struct Args {
    #[command(flatten)]
    database: DatabaseArgs,
    #[command(flatten)]
    iggy: IggyArgs,
    #[command(flatten)]
    llm: LlmArgs,
    #[command(flatten)]
    embedding: EmbeddingArgs,
    /// Where the card vectors live: a local directory, or an object store url.
    #[arg(
        long = "lancedb-uri",
        env = "LANCEDB_URI",
        default_value = "./data/lancedb"
    )]
    lancedb_uri: String,
    /// Cosine similarity from which an action is taken for an existing card.
    #[arg(
        long = "dedup-threshold",
        env = "DEDUP_THRESHOLD",
        default_value_t = DEFAULT_DEDUP_THRESHOLD
    )]
    dedup_threshold: f32,
    #[arg(
        long = "dedup-gray-floor",
        env = "DEDUP_GRAY_FLOOR",
        default_value_t = DEFAULT_DEDUP_GRAY_FLOOR
    )]
    dedup_gray_floor: f32,
    #[command(flatten)]
    exchange: ExchangeArgs,
    #[command(flatten)]
    authz: AuthzArgs,
    #[command(flatten)]
    provisioner: ProvisionerArgs,
    #[command(flatten)]
    delegation: DelegationArgs,
    #[command(flatten)]
    secrets: SecretsArgs,
    #[command(flatten)]
    attachments: AttachmentArgs,
    /// Price of the model, in micro-units per million input tokens (0 for a local model).
    #[arg(
        long = "llm-price-input",
        env = "LLM_PRICE_INPUT_PER_MTOK_MICROS",
        default_value_t = 0
    )]
    price_input: u64,
    #[arg(
        long = "llm-price-output",
        env = "LLM_PRICE_OUTPUT_PER_MTOK_MICROS",
        default_value_t = 0
    )]
    price_output: u64,
    /// How many runs execute at once.
    #[arg(
        long = "worker-concurrency",
        env = "WORKER_CONCURRENCY",
        default_value_t = 2
    )]
    concurrency: usize,
    #[command(flatten)]
    executor: ExecutorArgs,
    #[command(flatten)]
    github: GithubArgs,
    #[command(flatten)]
    integrations: IntegrationsArgs,
    /// Base URL of the console, to link a card from its pull request.
    #[arg(long = "console-url", env = "CONSOLE_URL")]
    console_url: Option<String>,
    #[command(flatten)]
    smtp: SmtpArgs,
    #[command(flatten)]
    slack: SlackArgs,
    #[command(flatten)]
    health: HealthArgs,
    #[command(flatten)]
    log: LogArgs,
    #[command(flatten)]
    observability: ObservabilityArgs,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let args = Args::parse();
    let _telemetry = matos_telemetry::init("matos-worker", &args.log, &args.observability)?;

    anyhow::ensure!(
        args.dedup_gray_floor <= args.dedup_threshold,
        "DEDUP_GRAY_FLOOR ({}) must not exceed DEDUP_THRESHOLD ({})",
        args.dedup_gray_floor,
        args.dedup_threshold
    );

    let pool = postgres::connect(&args.database.url, args.database.max_connections)
        .await
        .context("connecting to postgres")?;
    let key =
        args.delegation.key.as_deref().context(
            "DELEGATION_KEY is required: the worker reads the delegations the API sealed",
        )?;
    let mut usecase = match args.authz.policies().map_err(anyhow::Error::msg)? {
        Policies::Authzen {
            client_id,
            client_secret,
        } => MatosUseCase::with_policies(pool.clone(), client_id, client_secret),
        Policies::AllowAll => MatosUseCase::allowing_everything(pool.clone()),
    }
    .with_cipher(SecretCipher::from_base64(key)?);
    match &args.secrets.key {
        Some(key) => {
            usecase = usecase.with_secrets_cipher(
                SecretCipher::from_base64(key).context("SECRETS_KEY is unusable")?,
            );
        }
        None => tracing::warn!(
            "SECRETS_KEY is unset: the organizations' provider keys cannot be read, every run uses the default endpoint"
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
        None => tracing::warn!("S3_* is unset: free attachments are not swept"),
    }
    let bus = IggyEventBus::connect(&args.iggy)
        .await
        .context("connecting to iggy")?;
    let writer_agent = args
        .delegation
        .agents
        .first()
        .cloned()
        .context("PIPELINE_AGENTS names no writer agent")?;
    let default_models = ModelAssignments::defaults(&args.llm.model, &args.embedding.model);
    let embedder = RigEmbedder::new(&args.llm)?;
    let vectors = LanceVectorStore::open(&args.lancedb_uri)
        .await
        .context("opening the vector store")?;
    let indexer = CardIndexer::new(
        usecase.clone(),
        bus.clone(),
        embedder.clone(),
        vectors.clone(),
        default_models.clone(),
    );
    let meeting = MeetingPipeline::new(
        usecase.clone(),
        RigAgentRuntime::new(&args.llm)?,
        args.exchange.exchanger()?,
        embedder,
        vectors,
        PipelineConfig {
            writer_agent,
            pricing: Pricing {
                input_per_million_micros: args.price_input,
                output_per_million_micros: args.price_output,
            },
            max_attempts: 3,
            stale_after: Duration::from_secs(15 * 60),
            dedup_threshold: args.dedup_threshold,
            dedup_gray_floor: args.dedup_gray_floor,
            default_models: default_models.clone(),
        },
    );
    let executor = executor_from(&args, usecase.clone()).await;
    let status = match &executor {
        Executor::Ready { .. } => ExecutorStatus {
            enabled: true,
            reason: None,
        },
        Executor::Disabled { reason } => ExecutorStatus {
            enabled: false,
            reason: Some(reason.clone()),
        },
    };
    if let Err(error) = usecase.record_executor_status(&status).await {
        tracing::warn!(%error, "the executor status was not recorded");
    }
    let intervention = InterventionPipeline::new(
        usecase.clone(),
        RigIntegrator::new(&args.llm)?,
        integrations_connector(&args.integrations)?,
        InterventionConfig {
            stale_after: INTERVENTION_DEADLINE + Duration::from_secs(5 * 60),
            default_models: default_models.clone(),
            console_url: args.console_url.clone(),
            deadline: INTERVENTION_DEADLINE,
        },
    )
    .with_prices(price_book());
    let mcp_http =
        McpHttp::new(network_policy(&args.integrations)).context("building the MCP client")?;
    let code_host = GithubApps::new(
        usecase.clone(),
        GithubBases {
            api_base: args.github.api_base.clone(),
            web_base: args.github.web_base.clone(),
        },
    )
    .map_err(|error| tracing::warn!(%error, "agents cannot start subtasks on a repository"))
    .ok();
    let agent_task = AgentTaskPipeline::new(
        usecase.clone(),
        RigIntegrator::new(&args.llm)?,
        mcp_http.clone(),
        mcp_http,
        code_host,
        AgentReaders {
            files: (RigDocumentReaders::new()?, RigTranscribers::new()?),
            pages: WebPages::new().context("building the web page reader")?,
        },
        AgentTaskConfig::new(
            default_models.clone(),
            args.console_url.clone(),
            price_book(),
        ),
    );
    let routines = RoutineScheduler::new(
        usecase.clone(),
        GithubApps::new(
            usecase.clone(),
            GithubBases {
                api_base: args.github.api_base.clone(),
                web_base: args.github.web_base.clone(),
            },
        )
        .map_err(|error| tracing::warn!(%error, "GitHub routine passages get no comment"))
        .ok(),
        args.console_url.clone(),
    );
    let identities = match args.provisioner.provisioner(&args.exchange)? {
        Some(provisioner) => Some(IdentitySweeper::new(usecase.clone(), provisioner)),
        None => {
            tracing::warn!(
                "PROVISIONER_CLIENT_ID is unset: new agents get no FerrisKey client and keep a pending identity"
            );
            None
        }
    };
    let inbox = InboxProjector::new(usecase.clone());
    let notifier = Notifier::new(usecase.clone(), notification_channels(&args)?);
    let receipts = ReceiptSweeper::new(usecase.clone());
    let budget_sweeper = BudgetSweeper::new(usecase.clone());
    let approval_sweeper = ApprovalSweeper::new(usecase.clone());
    let attachment_sweep = usecase
        .attachments_enabled()
        .then(|| AttachmentSweeper::new(usecase.clone()));
    let execution = ExecutePipeline::new(
        usecase,
        executor,
        ExecuteConfig {
            max_attempts: 3,
            retry_base: Duration::from_secs(1),
            stale_after: Duration::from_secs(15 * 60),
            max_turns: args.executor.max_turns,
            deadline: Duration::from_secs(args.executor.deadline_secs),
            progress_every: Duration::from_secs(5),
            console_url: args.console_url.clone(),
            default_models,
            prices: executor_prices(),
        },
    );
    let pipeline = Dispatcher::new(meeting, execution, intervention, agent_task);
    let orchestrator = Orchestrator::new(
        Arc::new(pipeline),
        bus.clone(),
        args.concurrency,
        args.executor.concurrency,
    );

    let (stop, stopped) = watch::channel(false);
    tracing::info!(
        stream = %args.iggy.stream,
        model = %args.llm.model,
        embedding_model = %args.embedding.model,
        lancedb = %args.lancedb_uri,
        "worker started"
    );
    let health_listener = match args.health.port {
        Some(port) => {
            let listener = TcpListener::bind((args.health.host.as_str(), port))
                .await
                .context("binding the health port")?;
            tracing::info!(addr = %listener.local_addr()?, "health server listening");
            Some(listener)
        }
        None => None,
    };
    let health_pool = pool.clone();
    let health_bus = bus.clone();
    let mut health_stopped = stopped.clone();
    let relay = OutboxRelay::new(pool, bus, OutboxRelayConfig::default());
    let mut relay_stop = stopped.clone();
    let identities_stopped = stopped.clone();
    let (relayed, orchestrated, (), (), (), (), (), (), (), (), (), health, ()) = tokio::join!(
        relay.run(async move {
            let _ = relay_stop.wait_for(|stop| *stop).await;
        }),
        orchestrator.run(stopped.clone()),
        indexer.run(stopped.clone()),
        routines.run(stopped.clone()),
        async move {
            if let Some(identities) = identities {
                identities.run(identities_stopped).await;
            }
        },
        inbox.run(stopped.clone()),
        notifier.run(stopped.clone()),
        receipts.run(stopped.clone()),
        budget_sweeper.run(stopped.clone()),
        approval_sweeper.run(stopped.clone()),
        async move {
            if let Some(sweeper) = attachment_sweep {
                sweeper.run(stopped).await;
            }
        },
        async move {
            let Some(listener) = health_listener else {
                return Ok(());
            };
            matos_telemetry::serve_health(
                listener,
                move || {
                    let pool = health_pool.clone();
                    let bus = health_bus.clone();
                    async move {
                        let (postgres, iggy) = tokio::join!(postgres::ping(&pool), bus.ping());
                        postgres.is_ok() && iggy.is_ok()
                    }
                },
                async move {
                    let _ = health_stopped.wait_for(|stop| *stop).await;
                },
            )
            .await
        },
        async move {
            matos_telemetry::shutdown_signal().await;
            tracing::info!("worker stopping");
            let _ = stop.send(true);
        },
    );
    relayed?;
    orchestrated?;
    health.context("health server")?;
    tracing::info!("worker stopped");
    Ok(())
}

/// The channels notifications go through. Without any, or without
/// `CONSOLE_URL` for their links, the planner still runs and plans nothing,
/// so enabling a channel later does not replay the backlog.
fn notification_channels(args: &Args) -> anyhow::Result<NotificationChannels> {
    let smtp = args.smtp.smtp().map_err(anyhow::Error::msg)?;
    let slack = args.slack.slack().map_err(anyhow::Error::msg)?;
    let Some(console_url) = args.console_url.as_deref() else {
        if smtp.is_some() || slack.is_some() {
            tracing::warn!(
                "CONSOLE_URL is unset: notifications are disabled, their links would lead nowhere"
            );
        }
        return Ok(NotificationChannels::new("", None, None));
    };
    let email = smtp
        .map(|smtp| SmtpMailer::new(&smtp.url, &smtp.from))
        .transpose()
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    if email.is_none() {
        tracing::info!("NOTIFY_SMTP_URL is unset: notifications are not emailed");
    }
    let slack = slack.map(|slack| SlackBot::new(SecretToken::new(slack.bot_token)));
    if slack.is_none() {
        tracing::info!("NOTIFY_SLACK_BOT_TOKEN is unset: notifications are not sent to Slack");
    }
    Ok(NotificationChannels::new(console_url, email, slack))
}

fn network_policy(args: &IntegrationsArgs) -> NetworkPolicy {
    NetworkPolicy {
        allow_insecure_http: args.allow_insecure_http,
        allow_private_networks: args.allow_private_networks,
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

async fn executor_from(args: &Args, usecase: MatosUseCase) -> Executor<KubeTaskRunner, GithubApps> {
    match build_executor(args, usecase).await {
        Ok(executor) => executor,
        Err(reason) => {
            tracing::warn!(%reason, "card executions are disabled");
            Executor::Disabled { reason }
        }
    }
}

fn cache_config(args: &matos_args::ExecutorArgs) -> Option<CacheConfig> {
    let storage_class = args
        .cache_storage_class
        .as_deref()
        .filter(|c| !c.is_empty())?;
    Some(CacheConfig {
        storage_class: storage_class.to_owned(),
        size: args.cache_size.clone(),
        slots: NonZeroU16::new(args.cache_slots)?,
        bind_timeout: Duration::from_secs(args.cache_bind_timeout_secs),
    })
}

async fn build_executor(
    args: &Args,
    usecase: MatosUseCase,
) -> Result<Executor<KubeTaskRunner, GithubApps>, String> {
    let namespace = args
        .executor
        .namespace
        .as_deref()
        .ok_or("EXECUTOR_NAMESPACE is not set")?;
    let (Some(image), Some(proxy_url)) = (&args.executor.image, &args.executor.proxy_url) else {
        return Err("EXECUTOR_IMAGE and EXECUTOR_PROXY_URL are required for runs".into());
    };
    let mut config = KubeRunnerConfig::new(image.as_str(), proxy_url.as_str())
        .with_codex_image(args.executor.codex_image.clone())
        .with_antigravity_image(args.executor.antigravity_image.clone())
        .with_mistral_vibe_image(args.executor.mistral_vibe_image.clone())
        .with_limits(&args.executor.cpu_limit, &args.executor.memory_limit)
        .with_storage(
            &args.executor.storage_limit,
            &args.executor.workspace_size,
            &args.executor.tmp_size,
        )
        .with_cache(cache_config(&args.executor));
    config.namespace = namespace.to_owned();
    let runner = KubeTaskRunner::try_default(config)
        .await
        .map_err(|error| format!("le cluster Kubernetes est inaccessible : {error}"))?;
    let host = GithubApps::new(
        usecase,
        GithubBases {
            api_base: args.github.api_base.clone(),
            web_base: args.github.web_base.clone(),
        },
    )
    .map_err(|error| format!("le client GitHub est inutilisable : {error}"))?;
    Ok(Executor::Ready { runner, host })
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::Args;

    #[test]
    fn the_command_line_definition_is_valid() {
        Args::command().debug_assert();
    }
}
