use axum::{
    extract::{Request, State},
    http::{HeaderMap, Method, header::AUTHORIZATION},
    middleware::Next,
    response::Response,
};
use matos_auth::{Identity, TokenVerifier, unverified_issuer};
use matos_common::{ApiTokenId, CoreError};
use matos_core::{
    Organization,
    domain::{
        agent::SecretToken,
        api_token::{ApiToken, ApiTokenSecret},
        authorization::Subject,
    },
};

use crate::{ApiError, AppState};

/// The realm role FerrisKey gives the admins of an organization.
pub const ADMIN_ROLE: &str = "matos-admin";

/// Who is calling, inserted as a request extension by [`authenticate`].
#[derive(Debug, Clone)]
pub struct Caller {
    pub identity: Identity,
    pub organization: Organization,
    /// The caller's own bearer token, to exchange for an agent's on their behalf.
    pub token: SecretToken,
}

impl Caller {
    /// The caller as the policy decision point sees it.
    pub fn subject(&self) -> Subject {
        Subject {
            id: self.identity.subject.clone(),
            organization_id: self.organization.id,
            actor: self
                .identity
                .actor
                .as_ref()
                .and_then(|actor| actor.client_id.clone()),
            is_admin: self.identity.roles.iter().any(|role| role == ADMIN_ROLE),
        }
    }
}

/// The client id an API token caller's identity carries.
pub const API_TOKEN_CLIENT: &str = "matos-api-token";

/// Inserted next to the [`Caller`] when the request carries an API token
/// rather than a FerrisKey JWT.
#[derive(Debug, Clone, Copy)]
pub struct ApiTokenAuth {
    pub id: ApiTokenId,
}

/// The single user of an API running without sign-in (`AUTH_PROVIDER=none`):
/// an administrator of the local organization, whatever the request carries.
#[derive(Debug, Clone)]
pub struct LocalUser {
    organization: Organization,
}

/// The subject every request of an API without sign-in acts as.
pub const LOCAL_SUBJECT: &str = "local";

impl LocalUser {
    pub fn new(organization: Organization) -> Self {
        Self { organization }
    }

    pub fn organization(&self) -> &Organization {
        &self.organization
    }

    /// The caller every request becomes. It carries no token, so nothing can
    /// be exchanged for an agent on its behalf.
    pub fn caller(&self) -> Caller {
        Caller {
            identity: Identity {
                subject: LOCAL_SUBJECT.to_owned(),
                issuer: self.organization.issuer_url.clone(),
                client_id: "matos-console".to_owned(),
                username: Some(LOCAL_SUBJECT.to_owned()),
                email: None,
                display_name: Some("Local".to_owned()),
                actor: None,
                roles: vec![ADMIN_ROLE.to_owned()],
                scopes: vec![],
                expires_at: None,
            },
            organization: self.organization.clone(),
            token: SecretToken::new(String::new()),
        }
    }
}

/// Without sign-in every request is the local user's, token or not.
pub async fn authenticate_locally(
    State(user): State<LocalUser>,
    mut request: Request,
    next: Next,
) -> Response {
    request.extensions_mut().insert(user.caller());
    next.run(request).await
}

/// The realm that issued the token must belong to an organization before its
/// signature is even checked: no key is ever fetched from an unknown issuer.
pub async fn authenticate(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let token = bearer_token(request.headers())?.to_owned();
    if ApiTokenSecret::plausible(&token) {
        let (token, organization) = state
            .usecase
            .authenticate_api_token(&token)
            .await?
            .ok_or_else(|| ApiError::Unauthorized("invalid or expired API token".into()))?;
        if !token.scopes.allows_writes() && !is_safe(request.method()) {
            return Err(ApiError::Forbidden(Some(
                "the API token is limited to matos:read".into(),
            )));
        }
        request
            .extensions_mut()
            .insert(ApiTokenAuth { id: token.id });
        request
            .extensions_mut()
            .insert(api_token_caller(token, organization));
        return Ok(next.run(request).await);
    }
    let issuer = unverified_issuer(&token)?;
    let organization = state
        .usecase
        .organization_by_issuer(&issuer)
        .await
        .map_err(|error| match error {
            CoreError::NotFound => ApiError::Unauthorized("unknown issuer".into()),
            other => other.into(),
        })?;
    let identity = state
        .verifier
        .verify(&token, &organization.issuer_url)
        .await?;

    request.extensions_mut().insert(Caller {
        identity,
        organization,
        token: SecretToken::new(token),
    });
    Ok(next.run(request).await)
}

fn is_safe(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

/// The member who created the token, never an administrator: a token does not
/// carry realm roles, and has no FerrisKey token to exchange for an agent's.
fn api_token_caller(token: ApiToken, organization: Organization) -> Caller {
    Caller {
        identity: Identity {
            subject: token.member_subject,
            issuer: organization.issuer_url.clone(),
            client_id: API_TOKEN_CLIENT.to_owned(),
            username: None,
            email: None,
            display_name: Some(token.name.as_str().to_owned()),
            actor: None,
            roles: Vec::new(),
            scopes: token
                .scopes
                .names()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            expires_at: Some(token.expires_at),
        },
        organization,
        token: SecretToken::new(String::new()),
    }
}

fn bearer_token(headers: &HeaderMap) -> Result<&str, ApiError> {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .filter(|token| !token.is_empty())
        .ok_or_else(|| ApiError::Unauthorized("missing bearer token".into()))
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    #[test]
    fn the_local_user_is_an_administrator_of_the_local_organization() {
        let organization = Organization {
            id: matos_common::OrganizationId::new(),
            slug: matos_core::OrganizationSlug::try_from("local".to_owned()).unwrap(),
            name: "Local".into(),
            issuer_url: "matos:local".into(),
            created_at: chrono::Utc::now(),
        };
        let caller = LocalUser::new(organization.clone()).caller();
        let subject = caller.subject();

        assert_eq!(subject.id, LOCAL_SUBJECT);
        assert_eq!(subject.organization_id, organization.id);
        assert!(subject.is_admin);
        assert!(subject.actor.is_none());
    }

    #[test]
    fn an_api_token_caller_is_its_member_without_roles_or_token() {
        let organization = Organization {
            id: matos_common::OrganizationId::new(),
            slug: matos_core::OrganizationSlug::try_from("acme".to_owned()).unwrap(),
            name: "Acme".into(),
            issuer_url: "https://auth.example/realms/acme".into(),
            created_at: chrono::Utc::now(),
        };
        let secret = ApiTokenSecret::generate().unwrap();
        let token = ApiToken {
            id: ApiTokenId::new(),
            organization_id: organization.id,
            member_subject: "alice".into(),
            name: "ci".to_owned().try_into().unwrap(),
            scopes: matos_core::domain::api_token::ApiTokenScopes::parse(&["matos:read"]).unwrap(),
            token_hash: secret.hash(),
            expires_at: chrono::Utc::now(),
            created_at: chrono::Utc::now(),
            revoked_at: None,
        };
        let caller = api_token_caller(token, organization.clone());
        let subject = caller.subject();

        assert_eq!(subject.id, "alice");
        assert_eq!(subject.organization_id, organization.id);
        assert!(!subject.is_admin);
        assert!(subject.actor.is_none());
        assert_eq!(caller.identity.issuer, organization.issuer_url);
        assert!(caller.token.expose().is_empty());
    }

    #[test]
    fn only_safe_methods_are_reads() {
        assert!(is_safe(&Method::GET));
        assert!(is_safe(&Method::HEAD));
        assert!(!is_safe(&Method::POST));
        assert!(!is_safe(&Method::DELETE));
        assert!(!is_safe(&Method::PATCH));
    }

    #[test]
    fn reads_the_bearer_token() {
        let mut headers = HeaderMap::new();
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer abc"));
        assert_eq!(bearer_token(&headers).unwrap(), "abc");
    }

    #[test]
    fn rejects_missing_or_other_schemes() {
        let mut headers = HeaderMap::new();
        assert!(bearer_token(&headers).is_err());
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Basic abc"));
        assert!(bearer_token(&headers).is_err());
        headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer "));
        assert!(bearer_token(&headers).is_err());
    }
}
