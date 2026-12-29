use chrono::{DateTime, Utc};
use matos_common::{ConversationId, CoreError};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::{
    domain::{
        attachment::Attachment,
        authorization::{AccessRequest, Action, ResourceKind, Subject, require},
        budget::ports::BudgetRepository,
        conversation::{
            Conversation, Message,
            service::{
                ConversationService, NewConversation, NewMessage, StartedTurn, TurnOutcome,
                UpdateConversation,
            },
            turn::TurnError,
        },
        execution::{GithubInstallation, ports::GithubInstallationRepository},
        provider::{ModelTarget, NoTarget, service::ProviderService},
    },
    infrastructure::provider::postgres::PgProviderKeyRepository,
};

impl MatosUseCase {
    #[transactional(conversation, conversation_message, attachment, authz)]
    pub async fn create_conversation(
        &self,
        subject: Subject,
        command: NewConversation,
    ) -> Result<Conversation, CoreError> {
        let mut attachment_repository = attachment_repository;
        ConversationService::new(
            conversation_repository,
            conversation_message_repository,
            authz,
        )
        .create(subject, command, &mut attachment_repository)
        .await
    }

    #[transactional(conversation, conversation_message, authz)]
    pub async fn list_conversations(
        &self,
        subject: Subject,
    ) -> Result<Vec<Conversation>, CoreError> {
        ConversationService::new(
            conversation_repository,
            conversation_message_repository,
            authz,
        )
        .list(subject)
        .await
    }

    #[transactional(conversation, conversation_message, attachment, authz)]
    pub async fn get_conversation(
        &self,
        subject: Subject,
        id: ConversationId,
    ) -> Result<(Conversation, Vec<Message>, Vec<Attachment>), CoreError> {
        let mut attachment_repository = attachment_repository;
        ConversationService::new(
            conversation_repository,
            conversation_message_repository,
            authz,
        )
        .get(subject, id, &mut attachment_repository)
        .await
    }

    #[transactional(conversation, conversation_message, authz)]
    pub async fn check_conversation_writable(
        &self,
        subject: Subject,
        id: ConversationId,
    ) -> Result<Conversation, CoreError> {
        ConversationService::new(
            conversation_repository,
            conversation_message_repository,
            authz,
        )
        .check_writable(subject, id)
        .await
    }

    #[transactional(conversation, conversation_message, authz)]
    pub async fn update_conversation(
        &self,
        subject: Subject,
        id: ConversationId,
        command: UpdateConversation,
    ) -> Result<Conversation, CoreError> {
        ConversationService::new(
            conversation_repository,
            conversation_message_repository,
            authz,
        )
        .update(subject, id, command)
        .await
    }

    /// Takes the conversation's turn slot and stores the member's message,
    /// committed before any model call.
    pub async fn start_conversation_turn(
        &self,
        subject: Subject,
        id: ConversationId,
        message: Option<NewMessage>,
    ) -> Result<StartedTurn, TurnError> {
        self.start_turn_stored(subject, id, message)
            .await
            .map_err(TurnError::from)?
    }

    #[transactional(conversation, conversation_message, attachment, authz)]
    async fn start_turn_stored(
        &self,
        subject: Subject,
        id: ConversationId,
        message: Option<NewMessage>,
    ) -> Result<Result<StartedTurn, TurnError>, CoreError> {
        let mut attachment_repository = attachment_repository;
        match ConversationService::new(
            conversation_repository,
            conversation_message_repository,
            authz,
        )
        .start_turn(subject, id, message, &mut attachment_repository)
        .await
        {
            Ok(started) => Ok(Ok(started)),
            Err(TurnError::Core(error)) => Err(error),
            Err(refusal) => Ok(Err(refusal)),
        }
    }

    #[transactional(conversation, conversation_message, budget, authz)]
    pub async fn finish_conversation_turn(
        &self,
        subject: Subject,
        id: ConversationId,
        leased_at: DateTime<Utc>,
        outcome: TurnOutcome,
    ) -> Result<(), CoreError> {
        let reservation_id = outcome.reservation_id;
        let mut budget_repository = budget_repository;
        ConversationService::new(
            conversation_repository,
            conversation_message_repository,
            authz,
        )
        .finish_turn(subject, id, leased_at, outcome)
        .await?;
        if let Some(reservation_id) = reservation_id {
            budget_repository
                .release(reservation_id, Utc::now())
                .await?;
        }
        Ok(())
    }

    #[transactional(conversation, conversation_message, authz)]
    pub async fn abandon_conversation_turn(
        &self,
        subject: Subject,
        id: ConversationId,
        leased_at: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        ConversationService::new(
            conversation_repository,
            conversation_message_repository,
            authz,
        )
        .abandon_turn(subject, id, leased_at)
        .await
    }

    #[transactional(model_assignment, authz)]
    pub async fn captain_target(
        &self,
        subject: Subject,
    ) -> Result<Result<ModelTarget, NoTarget>, CoreError> {
        let provider_repository = PgProviderKeyRepository::new(&tx, self.secrets.as_deref());
        ProviderService::new(provider_repository, model_assignment_repository, authz)
            .captain_target(subject)
            .await
    }

    /// The GitHub installation of the subject's organization, read through the
    /// policy decision point so the Captain's reads are decided and audited.
    #[transactional(github_installation, authz)]
    pub async fn read_github_installation(
        &self,
        subject: Subject,
    ) -> Result<Option<GithubInstallation>, CoreError> {
        let organization_id = subject.organization_id;
        require(
            authz,
            AccessRequest::new(
                subject,
                Action::GithubRead,
                ResourceKind::GithubInstallation,
                None,
            ),
        )
        .await?;
        let mut github_installation_repository = github_installation_repository;
        github_installation_repository.get(organization_id).await
    }
}
