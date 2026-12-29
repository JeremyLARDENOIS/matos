use std::fmt;

use clap::{Args, builder::NonEmptyStringValueParser};

fn masked(value: &Option<String>) -> &'static str {
    if value.is_some() { "***" } else { "unset" }
}

#[derive(Debug, Clone, Args)]
pub struct ServerArgs {
    /// Unset, the API listens on every interface, or on loopback only when it
    /// runs without sign-in (`AUTH_PROVIDER=none`).
    #[arg(long = "server-host", env = "SERVER_HOST")]
    pub host: Option<String>,

    #[arg(long = "server-port", env = "SERVER_PORT", default_value_t = 4100)]
    pub port: u16,

    #[arg(
        long = "allowed-origins",
        env = "ALLOWED_ORIGINS",
        value_delimiter = ',',
        default_value = "http://localhost:4080"
    )]
    pub allowed_origins: Vec<String>,
}

#[derive(Clone, Args)]
pub struct DatabaseArgs {
    #[arg(long = "database-url", env = "DATABASE_URL")]
    pub url: String,

    #[arg(
        long = "database-max-connections",
        env = "DATABASE_MAX_CONNECTIONS",
        default_value_t = 10
    )]
    pub max_connections: u32,
}

impl fmt::Debug for DatabaseArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DatabaseArgs")
            .field("url", &"***")
            .field("max_connections", &self.max_connections)
            .finish()
    }
}

impl ServerArgs {
    /// The address to listen on: an API without sign-in stays on loopback
    /// unless a host is set explicitly.
    pub fn host(&self, sign_in: AuthProvider) -> &str {
        match (&self.host, sign_in) {
            (Some(host), _) => host,
            (None, AuthProvider::Oidc) => "0.0.0.0",
            (None, AuthProvider::Disabled) => "127.0.0.1",
        }
    }
}

/// How the people using the API sign in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum AuthProvider {
    /// Tokens from the organization's OpenID Connect realm (FerrisKey).
    Oidc,
    /// No sign-in: every request is the single local user's. Local use only.
    #[value(name = "none")]
    Disabled,
}

#[derive(Debug, Clone, Args)]
pub struct AuthArgs {
    /// `oidc` verifies the tokens of the organization's realm; `none` signs no
    /// one in and treats every request as the single local user's.
    #[arg(
        id = "auth_provider",
        long = "auth-provider",
        env = "AUTH_PROVIDER",
        value_enum,
        default_value_t = AuthProvider::Oidc
    )]
    pub provider: AuthProvider,

    /// Client ids whose tokens the API accepts (`azp`).
    #[arg(
        long = "auth-accepted-clients",
        env = "AUTH_ACCEPTED_CLIENTS",
        value_delimiter = ',',
        default_value = "matos-console,matos-cli"
    )]
    pub accepted_clients: Vec<String>,

    /// Required `aud` with `oidc`: the API's resource indicator (RFC 8707),
    /// which the console requests at login. A public client (console, CLI)
    /// must send it as the RFC 8707 `resource` parameter on the
    /// authorization/device and token requests, otherwise `aud` does not
    /// match and the API returns 401.
    #[arg(
        long = "auth-audience",
        env = "AUTH_AUDIENCE",
        value_parser = NonEmptyStringValueParser::new()
    )]
    pub audience: Option<String>,

    /// Client id the `matos` CLI signs in with, announced by
    /// `GET /api/v1/auth/config`.
    #[arg(
        long = "auth-cli-client-id",
        env = "AUTH_CLI_CLIENT_ID",
        default_value = "matos-cli",
        value_parser = NonEmptyStringValueParser::new()
    )]
    pub cli_client_id: String,
}

impl AuthArgs {
    /// The audience tokens must carry: required with `oidc`, none without
    /// sign-in. Checked here rather than by clap, whose conditional
    /// requirements ignore the provider's default value.
    pub fn audience(&self) -> Result<Option<&str>, String> {
        match (self.provider, &self.audience) {
            (AuthProvider::Oidc, Some(audience)) => Ok(Some(audience)),
            (AuthProvider::Oidc, None) => Err("AUTH_AUDIENCE is required: the API's resource indicator, which tokens must carry (or set AUTH_PROVIDER=none for a single local user)".to_owned()),
            (AuthProvider::Disabled, _) => Ok(None),
        }
    }
}

/// What carries events between the services.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum EventBus {
    /// Apache Iggy, fed by the Postgres outbox.
    Iggy,
    /// No bus: the service runs alone and gets no events from the others.
    #[value(name = "none")]
    Disabled,
}

#[derive(Debug, Clone, Args)]
pub struct EventBusArgs {
    /// `iggy` carries events between the services; `none` runs a service alone,
    /// without the events of the others.
    #[arg(
        id = "event_bus",
        long = "event-bus",
        env = "EVENT_BUS",
        value_enum,
        default_value_t = EventBus::Iggy
    )]
    pub bus: EventBus,
}

/// How a service decides whether a request is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum AuthzEngine {
    /// Ask the AuthZEN decision point of the organization's FerrisKey realm.
    Authzen,
    /// Allow every request without any policy. For a single-user local setup only.
    AllowAll,
}

/// The decision point a service is built with, once its settings are checked.
#[derive(PartialEq, Eq)]
pub enum Policies<'a> {
    Authzen {
        client_id: &'a str,
        client_secret: &'a str,
    },
    AllowAll,
}

impl fmt::Debug for Policies<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Authzen { client_id, .. } => f
                .debug_struct("Authzen")
                .field("client_id", client_id)
                .field("client_secret", &"***")
                .finish(),
            Self::AllowAll => f.write_str("AllowAll"),
        }
    }
}

#[derive(Clone, Args)]
pub struct AuthzArgs {
    /// `authzen` asks the organization's FerrisKey decision point; `allow-all`
    /// allows every request, for a single-user local setup only.
    #[arg(
        id = "authz_engine",
        long = "authz-engine",
        env = "AUTHZ_ENGINE",
        value_enum,
        default_value_t = AuthzEngine::Authzen
    )]
    pub engine: AuthzEngine,

    /// The client the decision point is asked as: the matos-api client.
    #[arg(
        id = "authz_client_id",
        long = "authz-client-id",
        env = "EXCHANGE_CLIENT_ID"
    )]
    pub client_id: Option<String>,

    #[arg(
        id = "authz_client_secret",
        long = "authz-client-secret",
        env = "EXCHANGE_CLIENT_SECRET",
        hide_env_values = true
    )]
    pub client_secret: Option<String>,
}

impl fmt::Debug for AuthzArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AuthzArgs")
            .field("engine", &self.engine)
            .field("client_id", &self.client_id)
            .field("client_secret", &masked(&self.client_secret))
            .finish()
    }
}

impl AuthzArgs {
    /// The decision point to build: the FerrisKey one needs its client, `allow-all` needs nothing.
    pub fn policies(&self) -> Result<Policies<'_>, String> {
        match self.engine {
            AuthzEngine::Authzen => {
                self.pdp_client()
                    .map(|(client_id, client_secret)| Policies::Authzen {
                        client_id,
                        client_secret,
                    })
            }
            AuthzEngine::AllowAll => Ok(Policies::AllowAll),
        }
    }

    pub fn pdp_client(&self) -> Result<(&str, &str), String> {
        match (&self.client_id, &self.client_secret) {
            (Some(id), Some(secret)) => Ok((id, secret)),
            _ => Err("EXCHANGE_CLIENT_ID and EXCHANGE_CLIENT_SECRET are required: the policy decision point is asked as the matos-api client (or set AUTHZ_ENGINE=allow-all for a single-user local setup)".to_owned()),
        }
    }
}

#[derive(Clone, Args)]
pub struct DelegationArgs {
    /// Base64 of 32 random bytes; seals the tokens agents act with between
    /// submission and execution. `openssl rand -base64 32`.
    #[arg(id = "delegation_key", long = "delegation-key", env = "DELEGATION_KEY")]
    pub key: Option<String>,

    /// Client ids of the agents a run acts through.
    #[arg(
        long = "pipeline-agents",
        env = "PIPELINE_AGENTS",
        value_delimiter = ',',
        default_value = "matos-agent-writer"
    )]
    pub agents: Vec<String>,
}

impl fmt::Debug for DelegationArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DelegationArgs")
            .field("key", &masked(&self.key))
            .field("agents", &self.agents)
            .finish()
    }
}

#[derive(Clone, Args)]
pub struct SecretsArgs {
    /// Base64 of 32 random bytes, distinct from `DELEGATION_KEY`; seals the
    /// providers' API keys at rest. `openssl rand -base64 32`.
    #[arg(id = "secrets_key", long = "secrets-key", env = "SECRETS_KEY")]
    pub key: Option<String>,
}

impl fmt::Debug for SecretsArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecretsArgs")
            .field("key", &masked(&self.key))
            .finish()
    }
}

#[derive(Clone, Args)]
pub struct AttachmentArgs {
    #[arg(id = "s3_endpoint", long = "s3-endpoint", env = "S3_ENDPOINT")]
    pub endpoint: Option<String>,

    #[arg(id = "s3_bucket", long = "s3-bucket", env = "S3_BUCKET")]
    pub bucket: Option<String>,

    #[arg(id = "s3_access_key", long = "s3-access-key", env = "S3_ACCESS_KEY")]
    pub access_key: Option<String>,

    #[arg(id = "s3_secret_key", long = "s3-secret-key", env = "S3_SECRET_KEY")]
    pub secret_key: Option<String>,

    #[arg(
        id = "s3_region",
        long = "s3-region",
        env = "S3_REGION",
        default_value = "us-east-1"
    )]
    pub region: String,

    #[arg(
        id = "attachment_hard_max_bytes",
        long = "attachment-hard-max-bytes",
        env = "ATTACHMENT_HARD_MAX_BYTES",
        default_value_t = 104_857_600
    )]
    pub hard_max_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3Settings {
    pub endpoint: String,
    pub bucket: String,
    pub access_key: String,
    pub secret_key: String,
    pub region: String,
}

impl AttachmentArgs {
    pub fn s3(&self) -> Result<Option<S3Settings>, String> {
        match (
            &self.endpoint,
            &self.bucket,
            &self.access_key,
            &self.secret_key,
        ) {
            (None, None, None, None) => Ok(None),
            (Some(endpoint), Some(bucket), Some(access_key), Some(secret_key)) => {
                Ok(Some(S3Settings {
                    endpoint: endpoint.clone(),
                    bucket: bucket.clone(),
                    access_key: access_key.clone(),
                    secret_key: secret_key.clone(),
                    region: self.region.clone(),
                }))
            }
            _ => Err(
                "S3_ENDPOINT, S3_BUCKET, S3_ACCESS_KEY and S3_SECRET_KEY must be set together"
                    .into(),
            ),
        }
    }
}

impl fmt::Debug for AttachmentArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AttachmentArgs")
            .field("endpoint", &self.endpoint)
            .field("bucket", &self.bucket)
            .field("access_key", &masked(&self.access_key))
            .field("secret_key", &masked(&self.secret_key))
            .field("region", &self.region)
            .field("hard_max_bytes", &self.hard_max_bytes)
            .finish()
    }
}

/// The SMTP relay the worker sends notification emails through. Email is
/// off while either is unset.
#[derive(Clone, Args)]
pub struct SmtpArgs {
    /// `smtps://user:password@host:465`.
    #[arg(
        id = "notify_smtp_url",
        long = "notify-smtp-url",
        env = "NOTIFY_SMTP_URL",
        hide_env_values = true
    )]
    pub url: Option<String>,

    /// The sender, e.g. `Matos <matos@example.com>`.
    #[arg(
        id = "notify_email_from",
        long = "notify-email-from",
        env = "NOTIFY_EMAIL_FROM"
    )]
    pub from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtpSettings {
    pub url: String,
    pub from: String,
}

impl SmtpArgs {
    pub fn smtp(&self) -> Result<Option<SmtpSettings>, String> {
        match (&self.url, &self.from) {
            (None, None) => Ok(None),
            (Some(url), Some(from)) => Ok(Some(SmtpSettings {
                url: url.clone(),
                from: from.clone(),
            })),
            _ => Err("NOTIFY_SMTP_URL and NOTIFY_EMAIL_FROM must be set together".into()),
        }
    }
}

impl fmt::Debug for SmtpArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SmtpArgs")
            .field("url", &masked(&self.url))
            .field("from", &self.from)
            .finish()
    }
}

/// The Slack App notifications go through: its bot token posts the
/// messages, its signing secret authenticates the button clicks. Slack is
/// off while either is unset.
#[derive(Clone, Args)]
pub struct SlackArgs {
    #[arg(
        id = "notify_slack_bot_token",
        long = "notify-slack-bot-token",
        env = "NOTIFY_SLACK_BOT_TOKEN",
        hide_env_values = true
    )]
    pub bot_token: Option<String>,

    #[arg(
        id = "notify_slack_signing_secret",
        long = "notify-slack-signing-secret",
        env = "NOTIFY_SLACK_SIGNING_SECRET",
        hide_env_values = true
    )]
    pub signing_secret: Option<String>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct SlackSettings {
    pub bot_token: String,
    pub signing_secret: String,
}

impl fmt::Debug for SlackSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlackSettings")
            .field("bot_token", &"***")
            .field("signing_secret", &"***")
            .finish()
    }
}

impl SlackArgs {
    pub fn slack(&self) -> Result<Option<SlackSettings>, String> {
        match (&self.bot_token, &self.signing_secret) {
            (None, None) => Ok(None),
            (Some(bot_token), Some(signing_secret)) => Ok(Some(SlackSettings {
                bot_token: bot_token.clone(),
                signing_secret: signing_secret.clone(),
            })),
            _ => Err(
                "NOTIFY_SLACK_BOT_TOKEN and NOTIFY_SLACK_SIGNING_SECRET must be set together"
                    .into(),
            ),
        }
    }
}

impl fmt::Debug for SlackArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SlackArgs")
            .field("bot_token", &masked(&self.bot_token))
            .field("signing_secret", &masked(&self.signing_secret))
            .finish()
    }
}

#[derive(Debug, Clone, Args)]
pub struct LogArgs {
    #[arg(long = "log-filter", env = "LOG_FILTER", default_value = "info")]
    pub filter: String,

    #[arg(long = "log-json", env = "LOG_JSON", default_value_t = false)]
    pub json: bool,
}

#[derive(Debug, Clone, Args)]
pub struct HealthArgs {
    #[arg(long = "health-host", env = "HEALTH_HOST", default_value = "0.0.0.0")]
    pub host: String,

    #[arg(long = "health-port", env = "HEALTH_PORT")]
    pub port: Option<u16>,
}

#[derive(Debug, Clone, Args)]
pub struct ObservabilityArgs {
    #[arg(long = "otlp-endpoint", env = "OTLP_ENDPOINT")]
    pub otlp_endpoint: Option<String>,
}

#[derive(Clone, Args)]
pub struct GithubArgs {
    #[arg(
        id = "github_api_base",
        long = "github-api-base",
        env = "GITHUB_API_BASE",
        default_value = "https://api.github.com"
    )]
    pub api_base: String,

    #[arg(
        id = "github_web_base",
        long = "github-web-base",
        env = "GITHUB_WEB_BASE",
        default_value = "https://github.com"
    )]
    pub web_base: String,

    /// The secret of the GitHub App webhook, `POST /api/v1/github/webhook`,
    /// which answers 404 while it is unset.
    #[arg(
        id = "github_webhook_secret",
        long = "github-webhook-secret",
        env = "GITHUB_WEBHOOK_SECRET",
        hide_env_values = true,
        value_parser = NonEmptyStringValueParser::new()
    )]
    pub webhook_secret: Option<String>,
}

impl fmt::Debug for GithubArgs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GithubArgs")
            .field("api_base", &self.api_base)
            .field("web_base", &self.web_base)
            .field("webhook_secret", &masked(&self.webhook_secret))
            .finish()
    }
}

#[derive(Debug, Clone, Args)]
pub struct IntegrationsArgs {
    #[arg(
        id = "integrations_allow_insecure_http",
        long = "integrations-allow-insecure-http",
        env = "INTEGRATIONS_ALLOW_INSECURE_HTTP",
        default_value_t = false
    )]
    pub allow_insecure_http: bool,

    #[arg(
        id = "integrations_allow_private_networks",
        long = "integrations-allow-private-networks",
        env = "INTEGRATIONS_ALLOW_PRIVATE_NETWORKS",
        default_value_t = false
    )]
    pub allow_private_networks: bool,
}

#[derive(Debug, Clone, Args)]
pub struct ExecutorArgs {
    /// Kubernetes namespace the task jobs run in. Unset, executions are off.
    #[arg(
        id = "executor_namespace",
        long = "executor-namespace",
        env = "EXECUTOR_NAMESPACE"
    )]
    pub namespace: Option<String>,

    #[arg(id = "executor_image", long = "executor-image", env = "EXECUTOR_IMAGE")]
    pub image: Option<String>,

    #[arg(
        id = "executor_codex_image",
        long = "executor-codex-image",
        env = "EXECUTOR_CODEX_IMAGE"
    )]
    pub codex_image: Option<String>,

    #[arg(
        id = "executor_antigravity_image",
        long = "executor-antigravity-image",
        env = "EXECUTOR_ANTIGRAVITY_IMAGE"
    )]
    pub antigravity_image: Option<String>,

    #[arg(
        id = "executor_mistral_vibe_image",
        long = "executor-mistral-vibe-image",
        env = "EXECUTOR_MISTRAL_VIBE_IMAGE"
    )]
    pub mistral_vibe_image: Option<String>,

    /// Base URL of the credentials proxy as the task pods reach it.
    #[arg(
        id = "executor_proxy_url",
        long = "executor-proxy-url",
        env = "EXECUTOR_PROXY_URL"
    )]
    pub proxy_url: Option<String>,

    #[arg(
        id = "executor_max_turns",
        long = "executor-max-turns",
        env = "EXECUTOR_MAX_TURNS",
        default_value_t = 50
    )]
    pub max_turns: u32,

    #[arg(
        id = "executor_deadline_secs",
        long = "executor-deadline-secs",
        env = "EXECUTOR_DEADLINE_SECS",
        default_value_t = 1800
    )]
    pub deadline_secs: u64,

    /// How many card executions the worker follows at once, apart from the
    /// other runs: each one holds a Kubernetes Job and a log stream.
    #[arg(
        id = "executor_concurrency",
        long = "executor-concurrency",
        env = "EXECUTOR_CONCURRENCY",
        default_value_t = 2
    )]
    pub concurrency: usize,

    /// CPU limit of a task pod, as a Kubernetes quantity.
    #[arg(
        id = "executor_cpu_limit",
        long = "executor-cpu-limit",
        env = "EXECUTOR_CPU_LIMIT",
        default_value = "2"
    )]
    pub cpu_limit: String,

    /// Memory limit of a task pod, as a Kubernetes quantity. A build or a test
    /// suite the agent runs counts against it.
    #[arg(
        id = "executor_memory_limit",
        long = "executor-memory-limit",
        env = "EXECUTOR_MEMORY_LIMIT",
        default_value = "2Gi"
    )]
    pub memory_limit: String,

    /// Ephemeral storage limit of a task pod, its writable directories included.
    #[arg(
        id = "executor_storage_limit",
        long = "executor-storage-limit",
        env = "EXECUTOR_STORAGE_LIMIT",
        default_value = "6Gi"
    )]
    pub storage_limit: String,

    /// Size of /workspace in a task pod: the clones and their build output.
    #[arg(
        id = "executor_workspace_size",
        long = "executor-workspace-size",
        env = "EXECUTOR_WORKSPACE_SIZE",
        default_value = "4Gi"
    )]
    pub workspace_size: String,

    /// Size of /tmp in a task pod, where compilers write their temporary files.
    #[arg(
        id = "executor_tmp_size",
        long = "executor-tmp-size",
        env = "EXECUTOR_TMP_SIZE",
        default_value = "1Gi"
    )]
    pub tmp_size: String,

    /// Storage class of the per-repository build cache. Unset or empty, no cache.
    #[arg(
        id = "executor_cache_storage_class",
        long = "executor-cache-storage-class",
        env = "EXECUTOR_CACHE_STORAGE_CLASS"
    )]
    pub cache_storage_class: Option<String>,

    /// Size of each per-repository build cache volume.
    #[arg(
        id = "executor_cache_size",
        long = "executor-cache-size",
        env = "EXECUTOR_CACHE_SIZE",
        default_value = "30Gi"
    )]
    pub cache_size: String,

    /// Locked slots in a build cache: the runs of one repository that can use it at once.
    #[arg(
        id = "executor_cache_slots",
        long = "executor-cache-slots",
        env = "EXECUTOR_CACHE_SLOTS",
        default_value_t = 2,
        value_parser = clap::value_parser!(u16).range(1..)
    )]
    pub cache_slots: u16,

    /// Seconds to wait for a build cache volume to bind before running without it.
    #[arg(
        id = "executor_cache_bind_timeout_secs",
        long = "executor-cache-bind-timeout-secs",
        env = "EXECUTOR_CACHE_BIND_TIMEOUT_SECS",
        default_value_t = 60
    )]
    pub cache_bind_timeout_secs: u64,
}

#[derive(Debug, Clone, Args)]
pub struct EgressProxyArgs {
    #[arg(
        id = "egress_proxy_host",
        long = "egress-proxy-host",
        env = "EGRESS_PROXY_HOST",
        default_value = "0.0.0.0"
    )]
    pub host: String,

    #[arg(
        id = "egress_proxy_port",
        long = "egress-proxy-port",
        env = "EGRESS_PROXY_PORT",
        default_value_t = 4130
    )]
    pub port: u16,

    #[arg(
        id = "egress_anthropic_base",
        long = "egress-anthropic-base",
        env = "EGRESS_ANTHROPIC_BASE",
        default_value = "https://api.anthropic.com"
    )]
    pub anthropic_base: String,

    #[arg(
        id = "egress_openai_base",
        long = "egress-openai-base",
        env = "EGRESS_OPENAI_BASE",
        default_value = "https://api.openai.com"
    )]
    pub openai_base: String,

    #[arg(
        id = "egress_google_base",
        long = "egress-google-base",
        env = "EGRESS_GOOGLE_BASE",
        default_value = "https://generativelanguage.googleapis.com"
    )]
    pub google_base: String,

    #[arg(
        id = "egress_mistral_base",
        long = "egress-mistral-base",
        env = "EGRESS_MISTRAL_BASE",
        default_value = "https://api.mistral.ai"
    )]
    pub mistral_base: String,

    #[arg(
        id = "egress_github_base",
        long = "egress-github-base",
        env = "EGRESS_GITHUB_BASE",
        default_value = "https://github.com"
    )]
    pub github_base: String,
}

/// Where an agent's repository work runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum AgentExecutor {
    /// A disposable Kubernetes pod per run, started by the worker.
    Kubernetes,
    /// A runner on a person's machine, which keeps a session per card and
    /// agent; the API talks to it over Iggy.
    Runner,
}

/// How a runner integrates a session's branch when the person names no
/// mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum RunnerIntegrationMode {
    /// Push the branch and open a pull request with `gh` on the runner.
    PullRequest,
    /// Rebase on the target branch and push there, fast forward only.
    Direct,
}

/// Whether another agent reviews a session's work after an author's turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum RunnerReview {
    /// Reviews run only when someone asks for one.
    Off,
    /// An author's turn that committed is reviewed, and the objections go
    /// back to the author.
    On,
}

#[derive(Debug, Clone, Args)]
pub struct AgentExecutorArgs {
    /// `kubernetes` runs repository work in the worker's pods; `runner` sends
    /// it to the runners over Iggy, as turns of a session.
    #[arg(
        id = "agent_executor",
        long = "agent-executor",
        env = "AGENT_EXECUTOR",
        value_enum,
        default_value_t = AgentExecutor::Kubernetes
    )]
    pub executor: AgentExecutor,

    /// The URL a runner clones; `{repository}` becomes the card's `owner/name`.
    /// The runner's own git credentials must reach it.
    #[arg(
        long = "runner-git-url-template",
        env = "RUNNER_GIT_URL_TEMPLATE",
        default_value = "git@github.com:{repository}.git",
        value_parser = NonEmptyStringValueParser::new()
    )]
    pub git_url_template: String,

    /// The branch a session starts from when nobody names one.
    #[arg(
        long = "runner-default-base-branch",
        env = "RUNNER_DEFAULT_BASE_BRANCH",
        default_value = "main",
        value_parser = NonEmptyStringValueParser::new()
    )]
    pub default_base_branch: String,

    /// A turn that runs longer is stopped by its runner.
    #[arg(
        long = "runner-turn-deadline-secs",
        env = "RUNNER_TURN_DEADLINE_SECS",
        default_value_t = 3600,
        value_parser = clap::value_parser!(u32).range(1..)
    )]
    pub turn_deadline_secs: u32,

    /// Runners push the session branch to the forge after a turn that added
    /// commits, with their own git credentials and behind their guard.
    #[arg(
        long = "runner-push",
        env = "RUNNER_PUSH",
        default_value_t = true,
        action = clap::ArgAction::Set
    )]
    pub push: bool,

    /// How a session's branch is integrated when the person names no mode.
    #[arg(
        long = "runner-integration-mode",
        env = "RUNNER_INTEGRATION_MODE",
        value_enum,
        default_value_t = RunnerIntegrationMode::PullRequest
    )]
    pub integration_mode: RunnerIntegrationMode,

    /// The branch a session is integrated into when the person names none.
    /// Unset, the session's base branch.
    #[arg(
        long = "runner-target-branch",
        env = "RUNNER_TARGET_BRANCH",
        value_parser = NonEmptyStringValueParser::new()
    )]
    pub target_branch: Option<String>,

    /// `on`: after an author's turn that committed (and pushed, when runners
    /// push), another agent reviews the work and its objections go back to
    /// the author.
    #[arg(
        long = "runner-review",
        env = "RUNNER_REVIEW",
        value_enum,
        default_value_t = RunnerReview::Off
    )]
    pub review: RunnerReview,

    /// Corrections sent back to the author before a person decides.
    #[arg(
        long = "runner-review-rounds",
        env = "RUNNER_REVIEW_ROUNDS",
        default_value_t = 2
    )]
    pub review_rounds: u32,

    /// The author's own CLI may review when the other one is not signed in
    /// on the runner; the verdict then says independence is reduced.
    #[arg(
        long = "runner-review-allow-same-harness",
        env = "RUNNER_REVIEW_ALLOW_SAME_HARNESS",
        default_value_t = false,
        action = clap::ArgAction::Set
    )]
    pub review_allow_same_harness: bool,
}

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, FromArgMatches, Parser, builder::Resettable, error::ErrorKind};

    use super::*;

    #[derive(Parser)]
    struct AuthCli {
        #[command(flatten)]
        auth: AuthArgs,
    }

    fn auth_without_environment() -> clap::Command {
        AuthCli::command().mut_arg("audience", |arg| arg.env(Resettable::Reset))
    }

    fn auth_from(args: &[&str]) -> AuthArgs {
        let matches = auth_without_environment()
            .mut_arg("auth_provider", |arg| arg.env(Resettable::Reset))
            .try_get_matches_from(args)
            .unwrap();
        AuthArgs::from_arg_matches(&matches).unwrap()
    }

    #[derive(Parser)]
    struct AgentExecutorCli {
        #[command(flatten)]
        executor: AgentExecutorArgs,
    }

    fn executor_from(args: &[&str]) -> AgentExecutorArgs {
        let command = [
            "agent_executor",
            "git_url_template",
            "default_base_branch",
            "turn_deadline_secs",
            "push",
            "integration_mode",
            "target_branch",
            "review",
            "review_rounds",
            "review_allow_same_harness",
        ]
        .into_iter()
        .fold(AgentExecutorCli::command(), |command, id| {
            command.mut_arg(id, |arg| arg.env(Resettable::Reset))
        });
        AgentExecutorArgs::from_arg_matches(&command.try_get_matches_from(args).unwrap()).unwrap()
    }

    #[test]
    fn repository_work_stays_on_kubernetes_unless_runners_are_asked_for() {
        let default = executor_from(&["bin"]);
        assert_eq!(default.executor, AgentExecutor::Kubernetes);
        assert_eq!(default.git_url_template, "git@github.com:{repository}.git");
        assert_eq!(default.default_base_branch, "main");
        assert_eq!(default.turn_deadline_secs, 3600);
        assert!(default.push);
        let runner = executor_from(&["bin", "--agent-executor", "runner"]);
        assert_eq!(runner.executor, AgentExecutor::Runner);
        assert!(!executor_from(&["bin", "--runner-push", "false"]).push);
        assert_eq!(default.integration_mode, RunnerIntegrationMode::PullRequest);
        assert_eq!(default.target_branch, None);
        let direct = executor_from(&[
            "bin",
            "--runner-integration-mode",
            "direct",
            "--runner-target-branch",
            "develop",
        ]);
        assert_eq!(direct.integration_mode, RunnerIntegrationMode::Direct);
        assert_eq!(direct.target_branch.as_deref(), Some("develop"));
    }

    #[test]
    fn reviews_are_off_unless_asked_for() {
        let default = executor_from(&["bin"]);
        assert_eq!(default.review, RunnerReview::Off);
        assert_eq!(default.review_rounds, 2);
        assert!(!default.review_allow_same_harness);
        let on = executor_from(&[
            "bin",
            "--runner-review",
            "on",
            "--runner-review-rounds",
            "0",
            "--runner-review-allow-same-harness",
            "true",
        ]);
        assert_eq!(on.review, RunnerReview::On);
        assert_eq!(on.review_rounds, 0);
        assert!(on.review_allow_same_harness);
    }

    #[test]
    fn the_audience_is_required() {
        let refused = auth_from(&["bin"]).audience().unwrap_err();
        assert!(refused.contains("AUTH_AUDIENCE"));
        assert!(refused.contains("AUTH_PROVIDER=none"));
    }

    #[test]
    fn an_empty_audience_is_refused() {
        let refused = auth_without_environment()
            .try_get_matches_from(["bin", "--auth-audience", ""])
            .unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::InvalidValue);
    }

    #[test]
    fn a_given_audience_is_kept() {
        let cli = AuthCli::parse_from(["bin", "--auth-audience", "http://api.test"]);
        assert_eq!(cli.auth.audience.as_deref(), Some("http://api.test"));
    }

    #[test]
    fn without_sign_in_no_audience_is_needed() {
        let auth = auth_from(&["bin", "--auth-provider", "none"]);
        assert_eq!(auth.provider, AuthProvider::Disabled);
        assert_eq!(auth.audience(), Ok(None));
    }

    #[derive(Parser)]
    struct ServerCli {
        #[command(flatten)]
        server: ServerArgs,
    }

    #[test]
    fn without_sign_in_the_api_stays_on_loopback_unless_told_otherwise() {
        let unset = ServerCli::command()
            .mut_arg("host", |arg| arg.env(Resettable::Reset))
            .try_get_matches_from(["bin"])
            .unwrap();
        let unset = ServerArgs::from_arg_matches(&unset).unwrap();
        assert_eq!(unset.host(AuthProvider::Disabled), "127.0.0.1");
        assert_eq!(unset.host(AuthProvider::Oidc), "0.0.0.0");

        let set = ServerCli::parse_from(["bin", "--server-host", "0.0.0.0"]);
        assert_eq!(set.server.host(AuthProvider::Disabled), "0.0.0.0");
    }

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        server: ServerArgs,
        #[command(flatten)]
        log: LogArgs,
        #[command(flatten)]
        observability: ObservabilityArgs,
    }

    #[test]
    fn defaults_apply_without_flags() {
        let cli = Cli::parse_from(["bin"]);
        assert_eq!(cli.server.port, 4100);
        assert_eq!(cli.server.allowed_origins, vec!["http://localhost:4080"]);
        assert_eq!(cli.log.filter, "info");
        assert!(cli.observability.otlp_endpoint.is_none());
    }

    #[test]
    fn debug_output_never_shows_a_secret() {
        let shown = format!(
            "{:?} {:?} {:?}",
            DelegationArgs {
                key: Some("delegation-leak".into()),
                agents: vec![]
            },
            SecretsArgs {
                key: Some("secrets-leak".into())
            },
            DatabaseArgs {
                url: "postgres://u:db-leak@h/d".into(),
                max_connections: 1
            },
        );
        for leak in ["delegation-leak", "secrets-leak", "db-leak"] {
            assert!(!shown.contains(leak), "{leak} in {shown}");
        }
    }

    #[derive(Parser)]
    struct AuthzCli {
        #[command(flatten)]
        authz: AuthzArgs,
    }

    #[test]
    fn the_pdp_is_asked_as_the_given_client() {
        let cli = AuthzCli::parse_from([
            "bin",
            "--authz-client-id",
            "matos-api",
            "--authz-client-secret",
            "s",
        ]);
        assert_eq!(cli.authz.pdp_client(), Ok(("matos-api", "s")));
        assert!(!format!("{:?}", cli.authz).contains("\"s\""));
    }

    #[test]
    fn a_missing_client_secret_is_refused_naming_both_variables() {
        let cli = AuthzCli::parse_from(["bin", "--authz-client-id", "matos-api"]);
        let refused = cli.authz.pdp_client().unwrap_err();
        assert!(refused.contains("EXCHANGE_CLIENT_ID"));
        assert!(refused.contains("EXCHANGE_CLIENT_SECRET"));
    }

    #[test]
    fn a_missing_client_id_is_refused() {
        let cli = AuthzCli::parse_from(["bin", "--authz-client-secret", "s"]);
        assert!(cli.authz.pdp_client().is_err());
    }

    #[test]
    fn the_ferriskey_decision_point_is_the_default_and_needs_its_client() {
        let unset = AuthzCli::parse_from(["bin"]);
        assert_eq!(unset.authz.engine, AuthzEngine::Authzen);
        assert!(
            unset
                .authz
                .policies()
                .unwrap_err()
                .contains("AUTHZ_ENGINE=allow-all")
        );

        let set = AuthzCli::parse_from([
            "bin",
            "--authz-client-id",
            "matos-api",
            "--authz-client-secret",
            "s",
        ]);
        assert_eq!(
            set.authz.policies(),
            Ok(Policies::Authzen {
                client_id: "matos-api",
                client_secret: "s",
            })
        );
    }

    #[test]
    fn allow_all_needs_no_decision_point_client() {
        let cli = AuthzCli::parse_from(["bin", "--authz-engine", "allow-all"]);
        assert_eq!(cli.authz.policies(), Ok(Policies::AllowAll));
    }

    #[derive(Parser)]
    struct EventBusCli {
        #[command(flatten)]
        event_bus: EventBusArgs,
    }

    #[test]
    fn iggy_is_the_default_event_bus_and_none_turns_it_off() {
        assert_eq!(
            EventBusCli::parse_from(["bin"]).event_bus.bus,
            EventBus::Iggy
        );
        assert_eq!(
            EventBusCli::parse_from(["bin", "--event-bus", "none"])
                .event_bus
                .bus,
            EventBus::Disabled
        );
        assert!(EventBusCli::try_parse_from(["bin", "--event-bus", "kafka"]).is_err());
    }

    #[test]
    fn an_unknown_engine_is_refused() {
        assert!(AuthzCli::try_parse_from(["bin", "--authz-engine", "cedar"]).is_err());
    }

    #[test]
    fn the_decision_point_secret_is_masked_in_the_policies() {
        let policies = Policies::Authzen {
            client_id: "matos-api",
            client_secret: "secret-leak",
        };
        assert!(!format!("{policies:?}").contains("secret-leak"));
    }

    #[derive(Parser)]
    struct GithubCli {
        #[command(flatten)]
        github: GithubArgs,
    }

    #[test]
    fn github_hosts_default_to_the_public_service() {
        let github = GithubCli::parse_from(["bin"]).github;
        assert_eq!(github.api_base, "https://api.github.com");
        assert_eq!(github.web_base, "https://github.com");
        assert_eq!(github.webhook_secret, None);
    }

    #[test]
    fn the_webhook_secret_is_read_and_never_shown() {
        let github =
            GithubCli::parse_from(["bin", "--github-webhook-secret", "s3cr3t-hook"]).github;
        assert_eq!(github.webhook_secret.as_deref(), Some("s3cr3t-hook"));
        let shown = format!("{github:?}");
        assert!(!shown.contains("s3cr3t-hook"), "{shown}");
        assert!(GithubCli::try_parse_from(["bin", "--github-webhook-secret", ""]).is_err());
    }

    #[derive(Parser)]
    struct IntegrationsCli {
        #[command(flatten)]
        integrations: IntegrationsArgs,
    }

    #[test]
    fn integrations_refuse_plain_http_and_private_networks_by_default() {
        let integrations = IntegrationsCli::parse_from(["bin"]).integrations;
        assert!(!integrations.allow_insecure_http);
        assert!(!integrations.allow_private_networks);
    }

    #[test]
    fn each_integrations_guard_is_lifted_on_its_own_flag() {
        let insecure =
            IntegrationsCli::parse_from(["bin", "--integrations-allow-insecure-http"]).integrations;
        assert!(insecure.allow_insecure_http);
        assert!(!insecure.allow_private_networks);
        let private = IntegrationsCli::parse_from(["bin", "--integrations-allow-private-networks"])
            .integrations;
        assert!(!private.allow_insecure_http);
        assert!(private.allow_private_networks);
    }

    #[derive(Parser)]
    struct ExecutorCli {
        #[command(flatten)]
        executor: ExecutorArgs,
    }

    #[test]
    fn executions_have_their_own_concurrency_defaulting_to_two() {
        assert_eq!(ExecutorCli::parse_from(["bin"]).executor.concurrency, 2);
        let cli = ExecutorCli::parse_from(["bin", "--executor-concurrency", "5"]);
        assert_eq!(cli.executor.concurrency, 5);
    }

    #[test]
    fn task_pod_limits_default_to_two_cpus_and_two_gibibytes() {
        let defaults = ExecutorCli::parse_from(["bin"]).executor;
        assert_eq!(defaults.cpu_limit, "2");
        assert_eq!(defaults.memory_limit, "2Gi");
        let cli = ExecutorCli::parse_from([
            "bin",
            "--executor-cpu-limit",
            "4",
            "--executor-memory-limit",
            "8Gi",
        ]);
        assert_eq!(cli.executor.cpu_limit, "4");
        assert_eq!(cli.executor.memory_limit, "8Gi");
    }

    #[test]
    fn task_pod_storage_defaults_to_six_gibibytes_with_four_for_the_workspace() {
        let defaults = ExecutorCli::parse_from(["bin"]).executor;
        assert_eq!(defaults.storage_limit, "6Gi");
        assert_eq!(defaults.workspace_size, "4Gi");
        assert_eq!(defaults.tmp_size, "1Gi");
    }

    #[test]
    fn the_build_cache_is_off_by_default_with_its_defaults_ready() {
        let defaults = ExecutorCli::parse_from(["bin"]).executor;
        assert_eq!(defaults.cache_storage_class, None);
        assert_eq!(defaults.cache_size, "30Gi");
        assert_eq!(defaults.cache_slots, 2);
        assert_eq!(defaults.cache_bind_timeout_secs, 60);
        let cli = ExecutorCli::parse_from([
            "bin",
            "--executor-cache-storage-class",
            "longhorn",
            "--executor-cache-slots",
            "4",
            "--executor-cache-bind-timeout-secs",
            "5",
        ]);
        assert_eq!(
            cli.executor.cache_storage_class.as_deref(),
            Some("longhorn")
        );
        assert_eq!(cli.executor.cache_slots, 4);
        assert_eq!(cli.executor.cache_bind_timeout_secs, 5);
    }

    #[test]
    fn a_build_cache_needs_at_least_one_slot() {
        assert!(ExecutorCli::try_parse_from(["bin", "--executor-cache-slots", "0"]).is_err());
    }

    #[test]
    fn the_mistral_vibe_image_is_unset_until_configured() {
        assert!(
            ExecutorCli::parse_from(["bin"])
                .executor
                .mistral_vibe_image
                .is_none()
        );
        let cli = ExecutorCli::parse_from(["bin", "--executor-mistral-vibe-image", "vibe:1"]);
        assert_eq!(cli.executor.mistral_vibe_image.as_deref(), Some("vibe:1"));
    }

    #[derive(Parser)]
    struct EgressCli {
        #[command(flatten)]
        proxy: EgressProxyArgs,
    }

    #[test]
    fn the_egress_proxy_reaches_mistral_by_default_and_on_override() {
        assert_eq!(
            EgressCli::parse_from(["bin"]).proxy.mistral_base,
            "https://api.mistral.ai"
        );
        let cli = EgressCli::parse_from(["bin", "--egress-mistral-base", "http://m:1"]);
        assert_eq!(cli.proxy.mistral_base, "http://m:1");
    }

    #[test]
    fn allowed_origins_split_on_commas() {
        let cli = Cli::parse_from(["bin", "--allowed-origins", "http://a,http://b"]);
        assert_eq!(cli.server.allowed_origins, vec!["http://a", "http://b"]);
    }

    #[derive(Parser)]
    struct AttachmentCli {
        #[command(flatten)]
        attachments: AttachmentArgs,
    }

    #[test]
    fn attachments_are_off_without_s3_and_refuse_a_partial_setup() {
        let none = AttachmentCli::parse_from(["bin"]).attachments;
        assert_eq!(none.s3(), Ok(None));
        assert_eq!(none.region, "us-east-1");
        assert_eq!(none.hard_max_bytes, 104_857_600);
        let partial = AttachmentCli::parse_from(["bin", "--s3-bucket", "b"]).attachments;
        assert!(partial.s3().is_err());
        let full = AttachmentCli::parse_from([
            "bin",
            "--s3-endpoint",
            "http://s3:9000",
            "--s3-bucket",
            "b",
            "--s3-access-key",
            "k",
            "--s3-secret-key",
            "s",
        ])
        .attachments;
        assert_eq!(full.s3().unwrap().unwrap().bucket, "b");
        assert!(!format!("{full:?}").contains("\"s\""));
    }

    #[derive(Parser)]
    struct NotifyCli {
        #[command(flatten)]
        smtp: SmtpArgs,
        #[command(flatten)]
        slack: SlackArgs,
    }

    #[test]
    fn notifications_are_off_until_both_halves_of_a_channel_are_set() {
        let none = NotifyCli::parse_from(["bin"]);
        assert_eq!(none.smtp.smtp().unwrap(), None);
        assert_eq!(none.slack.slack().unwrap(), None);
        let half = NotifyCli::parse_from([
            "bin",
            "--notify-smtp-url",
            "smtps://u:p@smtp.test:465",
            "--notify-slack-bot-token",
            "xoxb-secret",
        ]);
        assert!(half.smtp.smtp().is_err());
        assert!(half.slack.slack().is_err());
        let full = NotifyCli::parse_from([
            "bin",
            "--notify-smtp-url",
            "smtps://u:p@smtp.test:465",
            "--notify-email-from",
            "matos@acme.test",
            "--notify-slack-bot-token",
            "xoxb-secret",
            "--notify-slack-signing-secret",
            "signing-secret",
        ]);
        assert_eq!(full.smtp.smtp().unwrap().unwrap().from, "matos@acme.test");
        let slack = full.slack.slack().unwrap().unwrap();
        assert_eq!(slack.signing_secret, "signing-secret");
        for shown in [
            format!("{:?}", full.smtp),
            format!("{:?}", full.slack),
            format!("{slack:?}"),
        ] {
            for secret in ["xoxb-secret", "signing-secret", "u:p"] {
                assert!(!shown.contains(secret), "{shown}");
            }
        }
    }
}
