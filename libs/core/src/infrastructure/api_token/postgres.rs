use chrono::{DateTime, Utc};
use matos_common::{ApiTokenId, CoreError, OrganizationId};
use matos_macros::repository;
use uuid::Uuid;

use crate::{
    domain::api_token::{
        ApiToken, ApiTokenName, ApiTokenScopes, TokenHash, ports::ApiTokenRepository,
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

const LIST_LIMIT: i64 = 500;

#[repository(domain = ApiToken, backend = Postgres)]
pub struct PgApiTokenRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgApiTokenRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl ApiTokenRepository for PgApiTokenRepository<'_> {
    async fn insert(&mut self, token: &ApiToken) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let scopes: Vec<String> = token
            .scopes
            .names()
            .into_iter()
            .map(str::to_owned)
            .collect();
        sqlx::query!(
            r#"
            INSERT INTO api_tokens (
                id, organization_id, member_subject, name, scopes, token_hash,
                expires_at, created_at, revoked_at
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
            "#,
            token.id.0,
            token.organization_id.0,
            token.member_subject,
            token.name.as_str(),
            &scopes,
            token.token_hash.as_str(),
            token.expires_at,
            token.created_at,
            token.revoked_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn list_active(
        &mut self,
        organization_id: OrganizationId,
        member_subject: Option<String>,
        now: DateTime<Utc>,
    ) -> Result<Vec<ApiToken>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ApiTokenRow,
            r#"
            SELECT id, organization_id, member_subject, name, scopes, token_hash,
                   expires_at, created_at, revoked_at
            FROM api_tokens
            WHERE organization_id = $1
              AND ($2::TEXT IS NULL OR member_subject = $2)
              AND revoked_at IS NULL
              AND expires_at > $3
            ORDER BY created_at DESC, id DESC
            LIMIT $4
            "#,
            organization_id.0,
            member_subject,
            now,
            LIST_LIMIT,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(ApiToken::try_from)
        .collect()
    }

    async fn find(
        &mut self,
        organization_id: OrganizationId,
        id: ApiTokenId,
    ) -> Result<Option<ApiToken>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ApiTokenRow,
            r#"
            SELECT id, organization_id, member_subject, name, scopes, token_hash,
                   expires_at, created_at, revoked_at
            FROM api_tokens
            WHERE organization_id = $1 AND id = $2
            "#,
            organization_id.0,
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(ApiToken::try_from)
        .transpose()
    }

    async fn revoke(
        &mut self,
        organization_id: OrganizationId,
        id: ApiTokenId,
        at: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE api_tokens
            SET revoked_at = $3
            WHERE organization_id = $1 AND id = $2 AND revoked_at IS NULL
            "#,
            organization_id.0,
            id.0,
            at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn find_by_hash(&mut self, hash: &TokenHash) -> Result<Option<ApiToken>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query_as!(
            ApiTokenRow,
            r#"
            SELECT id, organization_id, member_subject, name, scopes, token_hash,
                   expires_at, created_at, revoked_at
            FROM api_tokens
            WHERE token_hash = $1
            "#,
            hash.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .map(ApiToken::try_from)
        .transpose()
    }
}

struct ApiTokenRow {
    id: Uuid,
    organization_id: Uuid,
    member_subject: String,
    name: String,
    scopes: Vec<String>,
    token_hash: String,
    expires_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    revoked_at: Option<DateTime<Utc>>,
}

impl TryFrom<ApiTokenRow> for ApiToken {
    type Error = CoreError;

    fn try_from(row: ApiTokenRow) -> Result<Self, Self::Error> {
        Ok(Self {
            id: ApiTokenId(row.id),
            organization_id: OrganizationId(row.organization_id),
            member_subject: row.member_subject,
            name: ApiTokenName::try_from(row.name)?,
            scopes: ApiTokenScopes::parse(&row.scopes)?,
            token_hash: TokenHash::from_stored(row.token_hash)?,
            expires_at: row.expires_at,
            created_at: row.created_at,
            revoked_at: row.revoked_at,
        })
    }
}
