use axum::{Extension, Json, extract::State};
use axum_extra::routing::TypedPath;
use chrono::{DateTime, SecondsFormat, Utc};
use matos_common::OrganizationId;
use matos_core::domain::member::Member;
use matos_handlers::{ApiError, AppState, Caller};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(TypedPath)]
#[typed_path("/api/v1/me")]
pub struct MePath;

#[derive(Debug, Serialize, ToSchema)]
pub struct MeResponse {
    pub subject: String,
    pub username: Option<String>,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub organization: MeOrganization,
    pub roles: Vec<String>,
    pub scopes: Vec<String>,
    pub token_expires_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MeOrganization {
    pub id: OrganizationId,
    pub slug: String,
    pub name: String,
}

impl From<Caller> for MeResponse {
    fn from(
        Caller {
            identity,
            organization,
            ..
        }: Caller,
    ) -> Self {
        Self {
            subject: identity.subject,
            username: identity.username,
            email: identity.email,
            display_name: identity.display_name,
            roles: identity.roles,
            scopes: identity.scopes,
            token_expires_at: identity.expires_at.as_ref().map(rfc3339),
            organization: MeOrganization {
                id: organization.id,
                slug: organization.slug.as_str().to_owned(),
                name: organization.name,
            },
        }
    }
}

fn rfc3339(at: &DateTime<Utc>) -> String {
    at.to_rfc3339_opts(SecondsFormat::Secs, true)
}

#[utoipa::path(
    get,
    path = "/api/v1/me",
    operation_id = "getMe",
    tag = super::TAG,
    responses(
        (status = 200, description = "The caller and their organization; a human caller is also recorded as a member of the organization, whom cards can be assigned to", body = MeResponse),
        (status = 401, description = "Missing or invalid token", body = matos_handlers::errors::ApiErrorResponse),
    ),
    security(("bearer_auth" = []))
)]
pub async fn handler(
    _: MePath,
    State(state): State<AppState>,
    Extension(caller): Extension<Caller>,
) -> Result<Json<MeResponse>, ApiError> {
    if caller.identity.actor.is_none() {
        state.usecase.record_member(member_of(&caller)).await?;
    }
    Ok(Json(caller.into()))
}

fn member_of(caller: &Caller) -> Member {
    let identity = &caller.identity;
    let name = [
        identity.display_name.as_deref(),
        identity.username.as_deref(),
        identity.email.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|name| !name.is_empty())
    .unwrap_or(&identity.subject);
    Member {
        organization_id: caller.organization.id,
        subject: identity.subject.clone(),
        name: name.to_owned(),
        email: identity.email.clone(),
        last_seen_at: Utc::now(),
    }
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use matos_auth::Identity;
    use matos_core::{Organization, OrganizationSlug, domain::agent::SecretToken};

    use super::*;

    fn caller(roles: &[&str], scopes: &[&str], expires_at: Option<DateTime<Utc>>) -> Caller {
        let organization = Organization {
            id: OrganizationId::new(),
            slug: OrganizationSlug::try_from("acme".to_owned()).unwrap(),
            name: "Acme".into(),
            issuer_url: "http://idp/realms/acme".into(),
            created_at: Utc::now(),
        };
        Caller {
            identity: Identity {
                subject: "u1".into(),
                issuer: organization.issuer_url.clone(),
                client_id: "matos-console".into(),
                username: None,
                email: None,
                display_name: None,
                actor: None,
                roles: roles.iter().map(|role| (*role).to_owned()).collect(),
                scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
                expires_at,
            },
            organization,
            token: SecretToken::new("token"),
        }
    }

    #[test]
    fn me_returns_roles_scopes_and_expiry() {
        let expires_at = Utc.with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap();
        let me = MeResponse::from(caller(
            &["matos-admin"],
            &["openid", "profile"],
            Some(expires_at),
        ));
        assert_eq!(me.roles, ["matos-admin"]);
        assert_eq!(me.scopes, ["openid", "profile"]);
        assert_eq!(me.token_expires_at.as_deref(), Some("2026-01-02T03:04:05Z"));
    }

    #[test]
    fn a_token_without_expiry_serializes_a_null_expiry() {
        let me = MeResponse::from(caller(&[], &[], None));
        let json = serde_json::to_value(&me).unwrap();
        assert!(json["token_expires_at"].is_null());
        assert_eq!(json["scopes"], serde_json::json!([]));
        assert_eq!(json["roles"], serde_json::json!([]));
    }
}
