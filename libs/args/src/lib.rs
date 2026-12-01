use std::fmt;

use clap::{Args, builder::NonEmptyStringValueParser};

fn masked(value: &Option<String>) -> &'static str {
    if value.is_some() { "***" } else { "unset" }
}

#[derive(Debug, Clone, Args)]
pub struct ServerArgs {
    #[arg(long = "server-host", env = "SERVER_HOST", default_value = "0.0.0.0")]
    pub host: String,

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

#[derive(Debug, Clone, Args)]
pub struct AuthArgs {
    /// Client ids whose tokens the API accepts (`azp`).
    #[arg(
        long = "auth-accepted-clients",
        env = "AUTH_ACCEPTED_CLIENTS",
        value_delimiter = ',',
        default_value = "matos-console"
    )]
    pub accepted_clients: Vec<String>,

    /// Required `aud`: the API's resource indicator (RFC 8707), which the
    /// console requests at login.
    #[arg(
        long = "auth-audience",
        env = "AUTH_AUDIENCE",
        value_parser = NonEmptyStringValueParser::new()
    )]
    pub audience: String,
}

#[derive(Clone, Args)]
pub struct AuthzArgs {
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
            .field("client_id", &self.client_id)
            .field("client_secret", &masked(&self.client_secret))
            .finish()
    }
}

impl AuthzArgs {
    pub fn pdp_client(&self) -> Result<(&str, &str), String> {
        match (&self.client_id, &self.client_secret) {
            (Some(id), Some(secret)) => Ok((id, secret)),
            _ => Err("EXCHANGE_CLIENT_ID and EXCHANGE_CLIENT_SECRET are required: the policy decision point is asked as the matos-api client".to_owned()),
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

#[derive(Debug, Clone, Args)]
pub struct LogArgs {
    #[arg(long = "log-filter", env = "LOG_FILTER", default_value = "info")]
    pub filter: String,

    #[arg(long = "log-json", env = "LOG_JSON", default_value_t = false)]
    pub json: bool,
}

#[derive(Debug, Clone, Args)]
pub struct ObservabilityArgs {
    #[arg(long = "otlp-endpoint", env = "OTLP_ENDPOINT")]
    pub otlp_endpoint: Option<String>,
}

#[derive(Debug, Clone, Args)]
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

#[cfg(test)]
mod tests {
    use clap::{CommandFactory, Parser, builder::Resettable, error::ErrorKind};

    use super::*;

    #[derive(Parser)]
    struct AuthCli {
        #[command(flatten)]
        auth: AuthArgs,
    }

    fn auth_without_environment() -> clap::Command {
        AuthCli::command().mut_arg("audience", |arg| arg.env(Resettable::Reset))
    }

    #[test]
    fn the_audience_is_required() {
        let refused = auth_without_environment()
            .try_get_matches_from(["bin"])
            .unwrap_err();
        assert_eq!(refused.kind(), ErrorKind::MissingRequiredArgument);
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
        assert_eq!(cli.auth.audience, "http://api.test");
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
}
