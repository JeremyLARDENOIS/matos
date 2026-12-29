mod agent_identity;
mod agent_memory;
mod agent_run;
mod agent_task_pipeline;
mod agent_task_trail;
mod api_token;
mod approval;
mod artifact;
mod attachment;
mod attachment_reading;
mod audit;
mod budget;
mod card;
mod checkpoint;
mod client;
mod conversation;
mod crew;
mod delegate_tool;
mod delegation;
mod diff_note;
mod document;
mod document_tool;
mod execute_pipeline;
mod execute_stream;
mod execution;
mod github_routine;
mod github_user;
mod inbox;
mod integration;
mod integration_action;
mod integration_revert;
mod intervene_pipeline;
mod intervention;
mod mcp;
mod notification;
mod organization;
mod page_tool;
mod pipeline;
mod provider;
mod receipt;
mod review;
mod review_relaunch;
mod routine;
mod routing;
mod run;
mod run_cancel;
mod run_event;
mod run_stream;
mod runner;
mod skill;
mod source;
mod transcription;
mod user_provider;
mod worksite;

use std::sync::Arc;

use matos_common::CoreError;
use sqlx::PgPool;

use crate::domain::agent::SecretToken;
#[cfg(feature = "test-policies")]
use crate::infrastructure::authorization::CedarPolicyEngine;
use crate::infrastructure::{
    attachment::{AttachmentSetup, AttachmentStorage},
    authorization::{
        AuditedAuthorizer, AuthzenAuthorizer, PdpCredentials, PgIssuers, PolicyEngine,
    },
    crypto::SecretCipher,
    postgres,
};

pub use agent_identity::IdentitySweep;
pub use agent_run::{
    AgentTaskSource, ExecutionAgentSource, RunDelegation, StartedAgentRun, TaskStage,
};
pub use agent_task_pipeline::{AgentReaders, AgentTaskConfig, AgentTaskPipeline};
pub use approval::DecidedApproval;
pub use budget::{BudgetSweep, OverrideGranted, STALE_RESERVATION_AFTER};
pub use client::RunCardLinks;
pub use delegation::DelegateSubtask;
pub use document::PreparedDocumentReading;
pub use document_tool::{READ_DOCUMENT_TOOL, read_document_spec};
pub use execute_pipeline::{ExecuteConfig, ExecutePipeline, ExecutionContext, Executor};
pub use execution::StartedExecution;
pub use intervene_pipeline::{InterventionConfig, InterventionPipeline};
pub use intervention::StartedIntervention;
pub use organization::LOCAL_ISSUER;
pub use pipeline::{MeetingPipeline, PipelineConfig, RunContext};
pub use provider::{ModelListing, ProviderFailure};
pub use review::RequestedReview;
pub use review_relaunch::{FixCiRefusal, StartedFix, WebhookOutcome};
pub use routing::{RouteCard, RoutedCard};
pub use run::{AgentDelegation, RunTimeline, SubmittedTranscript};
pub use run_cancel::RunCancellation;
pub use runner::{
    ACCEPT_WITHIN_SECS, CardSession, FinishedTurn, IntegrateSession, IntegratedSession, LoopStep,
    QueuedIntegration, QueuedTurn, TurnPosition,
};
pub use transcription::PreparedTranscription;

pub type MatosAuthorizer = AuditedAuthorizer<PolicyEngine>;

/// Long-lived and cloned into every request: never hold request-scoped state here.
#[derive(Clone)]
pub struct MatosUseCase {
    pub(crate) pool: PgPool,
    pub(crate) authz: MatosAuthorizer,
    /// Seals the delegated tokens kept between submission and execution.
    /// `None` without `DELEGATION_KEY`: submissions that need a delegation
    /// are then refused rather than stored in clear.
    pub(crate) cipher: Option<Arc<SecretCipher>>,
    /// Seals the organizations' provider API keys, with a key distinct from
    /// the delegation one. `None` without `SECRETS_KEY`: no key can then be
    /// stored or read, and the rest of the API is unaffected.
    pub(crate) secrets: Option<Arc<SecretCipher>>,
    pub(crate) attachments: Option<Arc<AttachmentSetup>>,
}

impl MatosUseCase {
    pub fn new(pool: PgPool, authz: MatosAuthorizer) -> Self {
        Self {
            pool,
            authz,
            cipher: None,
            secrets: None,
            attachments: None,
        }
    }

    pub fn with_cipher(mut self, cipher: SecretCipher) -> Self {
        self.cipher = Some(Arc::new(cipher));
        self
    }

    pub fn with_secrets_cipher(mut self, cipher: SecretCipher) -> Self {
        self.secrets = Some(Arc::new(cipher));
        self
    }

    pub fn with_attachments(mut self, storage: AttachmentStorage, hard_max_bytes: u64) -> Self {
        self.attachments = Some(Arc::new(AttachmentSetup {
            storage,
            hard_max_bytes,
        }));
        self
    }

    pub fn attachments_enabled(&self) -> bool {
        self.attachments.is_some()
    }

    pub(crate) fn cipher(&self) -> Result<&SecretCipher, CoreError> {
        self.cipher
            .as_deref()
            .ok_or_else(|| CoreError::Internal("DELEGATION_KEY is not configured".into()))
    }

    pub fn with_authzen_policies(pool: PgPool, credentials: PdpCredentials) -> Self {
        let authz_pool = postgres::authorization_pool(&pool);
        let engine = AuthzenAuthorizer::new(PgIssuers::new(authz_pool.clone()), credentials);
        let authz = AuditedAuthorizer::new(PolicyEngine::Authzen(engine), authz_pool);
        Self::new(pool, authz)
    }

    pub fn with_policies(pool: PgPool, client_id: &str, client_secret: &str) -> Self {
        Self::with_authzen_policies(
            pool,
            PdpCredentials {
                client_id: client_id.to_owned(),
                client_secret: SecretToken::new(client_secret),
            },
        )
    }

    /// Allows every request with no policy, each decision still audited: for a
    /// single-user local setup only, never for an organization with members.
    pub fn allowing_everything(pool: PgPool) -> Self {
        tracing::warn!(
            "authorization allows every request: no policy decides, decisions are only audited; use it for a single-user local setup only"
        );
        Self::with_engine(pool, PolicyEngine::AllowAll)
    }

    pub fn without_policies(pool: PgPool) -> Self {
        Self::with_engine(pool, PolicyEngine::DenyAll)
    }

    #[cfg(feature = "test-policies")]
    pub fn with_test_policies(pool: PgPool) -> Self {
        Self::with_engine(pool, PolicyEngine::Cedar(CedarPolicyEngine::new()))
    }

    fn with_engine(pool: PgPool, engine: PolicyEngine) -> Self {
        let authz = AuditedAuthorizer::new(engine, postgres::authorization_pool(&pool));
        Self::new(pool, authz)
    }

    pub async fn readiness(&self) -> Result<(), CoreError> {
        postgres::ping(&self.pool).await
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use matos_common::OrganizationId;
    use sqlx::postgres::PgPoolOptions;
    use uuid::Uuid;

    use super::*;
    use crate::{
        domain::authorization::Subject, infrastructure::authorization::fake_server::FakeServer,
    };

    #[tokio::test]
    async fn the_pdp_is_reached_while_the_transaction_holds_the_last_connection() {
        let Ok(url) = std::env::var("DATABASE_URL") else {
            eprintln!("skipped: DATABASE_URL is unset");
            return;
        };
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(Duration::from_secs(5))
            .connect(&url)
            .await
            .unwrap();
        let server = FakeServer::with_handler(|request| {
            let body = if request.path.ends_with("/token") {
                r#"{"access_token":"pdp-token","expires_in":3600}"#
            } else {
                r#"{"decision":true}"#
            };
            (200, body.to_owned())
        });
        let id = Uuid::now_v7();
        sqlx::query(
            "INSERT INTO organizations (id, slug, name, issuer_url) VALUES ($1, $2, 'Test', $3)",
        )
        .bind(id)
        .bind(format!("pdp-pool-{}", id.simple()))
        .bind(server.url(&format!("/realms/{}", id.simple())))
        .execute(&pool)
        .await
        .unwrap();
        let subject = Subject {
            id: "user-1".into(),
            organization_id: OrganizationId(id),
            actor: None,
            is_admin: false,
        };

        MatosUseCase::with_policies(pool, "matos-api", "secret")
            .list_approvals(subject, None)
            .await
            .unwrap();
    }
}
