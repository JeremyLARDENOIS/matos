use chrono::{SubsecRound, Utc};
use matos_common::{ApiTokenId, CoreError};
use matos_macros::transactional;

use super::MatosUseCase;
use crate::domain::{
    api_token::{
        ApiToken, IssuedApiToken,
        service::{ApiTokenService, CreateApiToken},
    },
    authorization::Subject,
    organization::{Organization, ports::OrganizationRepository},
};

impl MatosUseCase {
    #[transactional(api_token)]
    pub async fn create_api_token(
        &self,
        subject: Subject,
        command: CreateApiToken,
    ) -> Result<IssuedApiToken, CoreError> {
        ApiTokenService::new(api_token_repository)
            .create(subject, command, Utc::now().trunc_subsecs(6))
            .await
    }

    #[transactional(api_token)]
    pub async fn list_api_tokens(&self, subject: Subject) -> Result<Vec<ApiToken>, CoreError> {
        ApiTokenService::new(api_token_repository)
            .list(subject, Utc::now())
            .await
    }

    #[transactional(api_token)]
    pub async fn revoke_api_token(
        &self,
        subject: Subject,
        id: ApiTokenId,
    ) -> Result<(), CoreError> {
        ApiTokenService::new(api_token_repository)
            .revoke(subject, id, Utc::now().trunc_subsecs(6))
            .await
    }

    /// The active token a bearer designates and the organization it belongs to.
    #[transactional(api_token, organization)]
    pub async fn authenticate_api_token(
        &self,
        bearer: &str,
    ) -> Result<Option<(ApiToken, Organization)>, CoreError> {
        let mut organization_repository = organization_repository;
        let Some(token) = ApiTokenService::new(api_token_repository)
            .authenticate(bearer, Utc::now())
            .await?
        else {
            return Ok(None);
        };
        let organization = organization_repository
            .find(token.organization_id)
            .await?
            .ok_or(CoreError::NotFound)?;
        Ok(Some((token, organization)))
    }
}
