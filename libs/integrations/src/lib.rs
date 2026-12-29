mod attachment;
mod guard;
mod mcp;
mod n8n;
mod odoo;
mod odoo_json2;
mod odoo_jsonrpc;
mod web;

use std::sync::Arc;

use matos_common::CoreError;
use matos_core::domain::integration::{
    ConnectorFailure, InstanceConnection, IntegrationKind, ProbeReport, action::ActionRequest,
    ports::IntegrationConnector,
};
use serde_json::Value;

pub use mcp::McpHttp;
pub use web::WebPages;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NetworkPolicy {
    pub allow_insecure_http: bool,
    pub allow_private_networks: bool,
}

#[derive(Clone)]
pub struct HttpConnector {
    policy: NetworkPolicy,
    client: reqwest::Client,
    sessions: Arc<odoo_jsonrpc::Sessions>,
}

impl HttpConnector {
    pub fn new(policy: NetworkPolicy) -> Result<Self, CoreError> {
        Ok(Self {
            policy,
            client: guard::build_client(policy)?,
            sessions: Arc::default(),
        })
    }

    pub fn policy(&self) -> NetworkPolicy {
        self.policy
    }
}

impl IntegrationConnector for HttpConnector {
    async fn probe(
        &self,
        connection: &InstanceConnection,
    ) -> Result<ProbeReport, ConnectorFailure> {
        guard::check_target(self.policy, &connection.base_url).await?;
        match connection.kind {
            IntegrationKind::OdooJson2 => {
                odoo_json2::OdooJson2::new(&self.client, connection)
                    .probe()
                    .await
            }
            IntegrationKind::OdooJsonRpc => {
                odoo_jsonrpc::OdooJsonRpc::new(&self.client, connection, &self.sessions)
                    .probe()
                    .await
            }
            IntegrationKind::N8n => n8n::N8n::new(&self.client, connection).probe().await,
        }
    }

    async fn perform(
        &self,
        connection: &InstanceConnection,
        request: &ActionRequest,
    ) -> Result<Value, ConnectorFailure> {
        if request.family() != connection.kind.family() {
            return Err(ConnectorFailure::NotSupported(
                odoo::NOT_FOR_THIS_INSTANCE.into(),
            ));
        }
        guard::check_target(self.policy, &connection.base_url).await?;
        match connection.kind {
            IntegrationKind::OdooJson2 => {
                odoo_json2::OdooJson2::new(&self.client, connection)
                    .perform(request)
                    .await
            }
            IntegrationKind::OdooJsonRpc => {
                odoo_jsonrpc::OdooJsonRpc::new(&self.client, connection, &self.sessions)
                    .perform(request)
                    .await
            }
            IntegrationKind::N8n => {
                n8n::N8n::new(&self.client, connection)
                    .perform(request)
                    .await
            }
        }
    }
}
