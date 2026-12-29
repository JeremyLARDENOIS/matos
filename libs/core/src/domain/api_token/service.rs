use chrono::{DateTime, Utc};
use matos_common::{ApiTokenId, CoreError};

use super::{
    ApiToken, ApiTokenLifetime, ApiTokenName, ApiTokenScopes, ApiTokenSecret, IssuedApiToken,
    ports::ApiTokenRepository,
};
use crate::domain::authorization::Subject;

/// The most active tokens one member may hold at once.
pub const ACTIVE_TOKENS_PER_MEMBER: usize = 50;

#[derive(Debug, Clone)]
pub struct CreateApiToken {
    pub name: String,
    pub scopes: Vec<String>,
    pub expires_in: Option<i64>,
}

pub struct ApiTokenService<R> {
    repository: R,
}

impl<R: ApiTokenRepository> ApiTokenService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    /// Only a member signed in as themself creates a token: an agent acting
    /// for them may not.
    pub async fn create(
        mut self,
        subject: Subject,
        command: CreateApiToken,
        now: DateTime<Utc>,
    ) -> Result<IssuedApiToken, CoreError> {
        refuse_agents(&subject)?;
        let name = ApiTokenName::try_from(command.name)?;
        let scopes = ApiTokenScopes::parse(&command.scopes)?;
        let expires_at = ApiTokenLifetime::from_seconds(command.expires_in)?.expires_at(now);
        let held = self
            .repository
            .list_active(subject.organization_id, Some(subject.id.clone()), now)
            .await?
            .len();
        if held >= ACTIVE_TOKENS_PER_MEMBER {
            return Err(CoreError::Conflict(format!(
                "a member holds at most {ACTIVE_TOKENS_PER_MEMBER} active tokens"
            )));
        }
        let secret = ApiTokenSecret::generate()?;
        let token = ApiToken {
            id: ApiTokenId::new(),
            organization_id: subject.organization_id,
            member_subject: subject.id,
            name,
            scopes,
            token_hash: secret.hash(),
            expires_at,
            created_at: now,
            revoked_at: None,
        };
        self.repository.insert(&token).await?;
        Ok(IssuedApiToken { token, secret })
    }

    /// A member lists their own tokens, an administrator every one of the
    /// organization.
    pub async fn list(
        mut self,
        subject: Subject,
        now: DateTime<Utc>,
    ) -> Result<Vec<ApiToken>, CoreError> {
        refuse_agents(&subject)?;
        let member = (!subject.is_admin).then_some(subject.id);
        self.repository
            .list_active(subject.organization_id, member, now)
            .await
    }

    /// A member revokes their own tokens, an administrator any of the
    /// organization. Someone else's token is not found.
    pub async fn revoke(
        mut self,
        subject: Subject,
        id: ApiTokenId,
        now: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        refuse_agents(&subject)?;
        let token = self
            .repository
            .find(subject.organization_id, id)
            .await?
            .filter(|token| subject.is_admin || token.member_subject == subject.id)
            .ok_or(CoreError::NotFound)?;
        if token.revoked_at.is_some() {
            return Ok(());
        }
        self.repository
            .revoke(subject.organization_id, id, now)
            .await
    }

    /// The token a bearer designates, when it is neither revoked nor expired.
    pub async fn authenticate(
        mut self,
        bearer: &str,
        now: DateTime<Utc>,
    ) -> Result<Option<ApiToken>, CoreError> {
        if !ApiTokenSecret::plausible(bearer) {
            return Ok(None);
        }
        let hash = super::TokenHash::of(bearer);
        Ok(self
            .repository
            .find_by_hash(&hash)
            .await?
            .filter(|token| token.is_active(now)))
    }
}

fn refuse_agents(subject: &Subject) -> Result<(), CoreError> {
    match subject.actor {
        Some(_) => Err(CoreError::Forbidden {
            reason: Some("agents may not manage API tokens".into()),
        }),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use matos_common::OrganizationId;
    use mockall::predicate::{always, eq};

    use super::*;
    use crate::domain::api_token::ports::MockApiTokenRepository;

    fn member(organization_id: OrganizationId, id: &str, is_admin: bool) -> Subject {
        Subject {
            id: id.into(),
            organization_id,
            actor: None,
            is_admin,
        }
    }

    fn command(scopes: &[&str]) -> CreateApiToken {
        CreateApiToken {
            name: "github-actions".into(),
            scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
            expires_in: Some(31_536_000),
        }
    }

    fn stored(organization_id: OrganizationId, owner: &str, now: DateTime<Utc>) -> ApiToken {
        let secret = ApiTokenSecret::generate().unwrap();
        ApiToken {
            id: ApiTokenId::new(),
            organization_id,
            member_subject: owner.into(),
            name: ApiTokenName::try_from("ci".to_owned()).unwrap(),
            scopes: ApiTokenScopes::parse(&["matos:read"]).unwrap(),
            token_hash: secret.hash(),
            expires_at: now + Duration::days(1),
            created_at: now,
            revoked_at: None,
        }
    }

    #[tokio::test]
    async fn creating_stores_the_hash_and_returns_the_secret_once() {
        let organization_id = OrganizationId::new();
        let now = Utc::now();
        let mut repository = MockApiTokenRepository::new();
        repository
            .expect_list_active()
            .with(eq(organization_id), eq(Some("alice".to_owned())), eq(now))
            .returning(|_, _, _| Box::pin(async { Ok(Vec::new()) }));
        repository
            .expect_insert()
            .withf(move |token| {
                token.member_subject == "alice"
                    && token.organization_id == organization_id
                    && token.expires_at == now + Duration::seconds(31_536_000)
            })
            .returning(|_| Box::pin(async { Ok(()) }));

        let issued = ApiTokenService::new(repository)
            .create(
                member(organization_id, "alice", false),
                command(&["matos:read"]),
                now,
            )
            .await
            .unwrap();

        assert_eq!(issued.token.token_hash, issued.secret.hash());
        assert_eq!(issued.token.scopes.names(), ["matos:read"]);
    }

    #[tokio::test]
    async fn an_agent_acting_for_a_member_may_not_create_one() {
        let mut subject = member(OrganizationId::new(), "alice", true);
        subject.actor = Some("agent-ci".into());
        let error = ApiTokenService::new(MockApiTokenRepository::new())
            .create(subject, command(&["matos:read"]), Utc::now())
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Forbidden { .. }));
    }

    #[tokio::test]
    async fn unknown_scopes_are_refused_before_anything_is_stored() {
        let error = ApiTokenService::new(MockApiTokenRepository::new())
            .create(
                member(OrganizationId::new(), "alice", false),
                command(&["matos:admin"]),
                Utc::now(),
            )
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Invalid(_)));
    }

    #[tokio::test]
    async fn a_member_holding_too_many_tokens_gets_a_conflict() {
        let organization_id = OrganizationId::new();
        let now = Utc::now();
        let mut repository = MockApiTokenRepository::new();
        repository.expect_list_active().returning(move |_, _, _| {
            let held = (0..ACTIVE_TOKENS_PER_MEMBER)
                .map(|_| stored(organization_id, "alice", now))
                .collect();
            Box::pin(async move { Ok(held) })
        });
        let error = ApiTokenService::new(repository)
            .create(
                member(organization_id, "alice", false),
                command(&["matos:read"]),
                now,
            )
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::Conflict(_)));
    }

    #[tokio::test]
    async fn a_member_lists_their_own_tokens() {
        let organization_id = OrganizationId::new();
        let mut repository = MockApiTokenRepository::new();
        repository
            .expect_list_active()
            .with(eq(organization_id), eq(Some("alice".to_owned())), always())
            .times(1)
            .returning(|_, _, _| Box::pin(async { Ok(Vec::new()) }));
        ApiTokenService::new(repository)
            .list(member(organization_id, "alice", false), Utc::now())
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn an_admin_lists_every_token_of_the_organization() {
        let organization_id = OrganizationId::new();
        let mut repository = MockApiTokenRepository::new();
        repository
            .expect_list_active()
            .with(eq(organization_id), eq(None), always())
            .times(1)
            .returning(|_, _, _| Box::pin(async { Ok(Vec::new()) }));
        ApiTokenService::new(repository)
            .list(member(organization_id, "root", true), Utc::now())
            .await
            .unwrap();
    }

    fn holding(token: ApiToken) -> MockApiTokenRepository {
        let mut repository = MockApiTokenRepository::new();
        repository.expect_find().returning(move |_, _| {
            let found = token.clone();
            Box::pin(async move { Ok(Some(found)) })
        });
        repository
    }

    #[tokio::test]
    async fn someone_elses_token_is_not_found() {
        let organization_id = OrganizationId::new();
        let now = Utc::now();
        let token = stored(organization_id, "alice", now);
        let id = token.id;
        let mut repository = holding(token);
        repository.expect_revoke().never();
        let error = ApiTokenService::new(repository)
            .revoke(member(organization_id, "bob", false), id, now)
            .await
            .unwrap_err();
        assert!(matches!(error, CoreError::NotFound));
    }

    #[tokio::test]
    async fn an_admin_revokes_any_token_of_the_organization() {
        let organization_id = OrganizationId::new();
        let now = Utc::now();
        let token = stored(organization_id, "alice", now);
        let id = token.id;
        let mut repository = holding(token);
        repository
            .expect_revoke()
            .with(eq(organization_id), eq(id), eq(now))
            .times(1)
            .returning(|_, _, _| Box::pin(async { Ok(()) }));
        ApiTokenService::new(repository)
            .revoke(member(organization_id, "root", true), id, now)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn revoking_twice_keeps_the_first_date() {
        let organization_id = OrganizationId::new();
        let now = Utc::now();
        let mut token = stored(organization_id, "alice", now);
        token.revoked_at = Some(now - Duration::hours(1));
        let id = token.id;
        let mut repository = holding(token);
        repository.expect_revoke().never();
        ApiTokenService::new(repository)
            .revoke(member(organization_id, "alice", false), id, now)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn only_an_active_token_authenticates() {
        let organization_id = OrganizationId::new();
        let now = Utc::now();
        let secret = ApiTokenSecret::generate().unwrap();
        let mut active = stored(organization_id, "alice", now);
        active.token_hash = secret.hash();
        let mut revoked = active.clone();
        revoked.revoked_at = Some(now);
        let mut expired = active.clone();
        expired.expires_at = now;

        for (stored, expected) in [(active, true), (revoked, false), (expired, false)] {
            let mut repository = MockApiTokenRepository::new();
            let hash = secret.hash();
            repository
                .expect_find_by_hash()
                .withf(move |candidate| *candidate == hash)
                .returning(move |_| {
                    let stored = stored.clone();
                    Box::pin(async move { Ok(Some(stored)) })
                });
            let found = ApiTokenService::new(repository)
                .authenticate(secret.expose(), now)
                .await
                .unwrap();
            assert_eq!(found.is_some(), expected);
        }
    }

    #[tokio::test]
    async fn a_bearer_that_is_not_an_api_token_is_never_looked_up() {
        let found = ApiTokenService::new(MockApiTokenRepository::new())
            .authenticate("eyJhbGciOiJSUzI1NiJ9.e30.sig", Utc::now())
            .await
            .unwrap();
        assert!(found.is_none());
    }
}
