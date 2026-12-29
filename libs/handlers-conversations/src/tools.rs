use std::sync::Arc;

use matos_core::{
    MatosUseCase,
    application::{READ_DOCUMENT_TOOL, read_document_spec},
    domain::{
        attachment::{Attachment, ports::FileReaders},
        authorization::Subject,
        conversation::turn::{LocalTools, ToolSpec},
        execution::ports::CodeHost,
        integration::intervention::ToolAnswer,
    },
};
use serde_json::{Value, json};

pub const LIST_REPOSITORIES: &str = "list_repositories";
const MAX_REPOSITORIES: usize = 100;
const SUMMARY_MAX_CHARS: usize = 200;

/// The Captain's tools the API serves itself. Each call is decided by the
/// policy decision point: as the Captain acting for the member for the
/// repositories, as the member for the files they sent.
pub struct ApiTools<H, D> {
    pub usecase: MatosUseCase,
    pub code_host: Arc<H>,
    pub subject: Subject,
    pub member: Subject,
    pub documents: Vec<Attachment>,
    pub readers: Arc<D>,
}

impl<H: CodeHost, D: FileReaders> LocalTools for ApiTools<H, D> {
    fn definitions(&self) -> Vec<ToolSpec> {
        let mut tools = vec![ToolSpec {
            name: LIST_REPOSITORIES.to_owned(),
            description: "List the GitHub repositories (owner/name) the organization's installation can reach. Read-only. Use it when the mission targets a repository.".to_owned(),
            parameters: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        }];
        if !self.documents.is_empty() {
            tools.push(read_document_spec());
        }
        tools
    }

    async fn call(&self, name: &str, arguments: &Value) -> ToolAnswer {
        match name {
            LIST_REPOSITORIES => told(self.repositories().await),
            READ_DOCUMENT_TOOL => {
                self.usecase
                    .read_conversation_document(
                        self.member.clone(),
                        &self.documents,
                        arguments,
                        self.readers.as_ref(),
                    )
                    .await
            }
            _ => told(Err(format!("unknown tool {name}"))),
        }
    }
}

fn told(result: Result<String, String>) -> ToolAnswer {
    let succeeded = result.is_ok();
    let (Ok(text) | Err(text)) = result;
    ToolAnswer {
        succeeded,
        summary: text.chars().take(SUMMARY_MAX_CHARS).collect(),
        text,
    }
}

impl<H: CodeHost, D> ApiTools<H, D> {
    async fn repositories(&self) -> Result<String, String> {
        let installation = self
            .usecase
            .read_github_installation(self.subject.clone())
            .await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| {
                "github_not_connected: this organization has not connected GitHub".to_owned()
            })?;
        let repositories = self
            .code_host
            .repositories(self.subject.organization_id, installation.installation_id)
            .await
            .map_err(|error| error.to_string())?;
        if repositories.is_empty() {
            return Ok("The installation reaches no repository.".to_owned());
        }
        Ok(repositories
            .iter()
            .take(MAX_REPOSITORIES)
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n"))
    }
}
