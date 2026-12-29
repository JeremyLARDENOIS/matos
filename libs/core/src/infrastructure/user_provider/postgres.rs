use matos_common::{CoreError, OrganizationId};

use crate::{
    domain::{
        provider::ProviderKind,
        user_provider::{UserProviderPreference, ports::UserPreferenceRepository},
    },
    infrastructure::postgres::{SharedTx, map_sqlx_error},
};

pub struct PgUserPreferenceRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgUserPreferenceRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl UserPreferenceRepository for PgUserPreferenceRepository<'_> {
    async fn upsert(&mut self, preference: &UserProviderPreference) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        if preference.is_default {
            sqlx::query!(
                r#"
                UPDATE user_provider_preferences SET is_default = FALSE
                WHERE organization_id = $1 AND subject = $2 AND kind <> $3 AND is_default
                "#,
                preference.organization_id.0,
                preference.subject,
                preference.kind.as_str(),
            )
            .execute(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?;
        }
        sqlx::query!(
            r#"
            INSERT INTO user_provider_preferences
                (organization_id, subject, kind, default_model, is_default)
            VALUES ($1, $2, $3, $4, $5)
            ON CONFLICT (organization_id, subject, kind) DO UPDATE
            SET default_model = EXCLUDED.default_model, is_default = EXCLUDED.is_default
            "#,
            preference.organization_id.0,
            preference.subject,
            preference.kind.as_str(),
            preference.default_model,
            preference.is_default,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn list(
        &mut self,
        organization_id: OrganizationId,
        subject: &str,
    ) -> Result<Vec<UserProviderPreference>, CoreError> {
        let mut tx = self.tx.lock().await;
        let rows = sqlx::query!(
            r#"
            SELECT kind, default_model, is_default
            FROM user_provider_preferences
            WHERE organization_id = $1 AND subject = $2
            ORDER BY kind
            "#,
            organization_id.0,
            subject,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        rows.into_iter()
            .map(|row| {
                Ok(UserProviderPreference {
                    organization_id,
                    subject: subject.to_owned(),
                    kind: ProviderKind::try_from(row.kind.as_str())?,
                    default_model: row.default_model,
                    is_default: row.is_default,
                })
            })
            .collect()
    }

    async fn delete(
        &mut self,
        organization_id: OrganizationId,
        subject: &str,
        kind: ProviderKind,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            "DELETE FROM user_provider_preferences WHERE organization_id = $1 AND subject = $2 AND kind = $3",
            organization_id.0,
            subject,
            kind.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn set_default(
        &mut self,
        organization_id: OrganizationId,
        subject: &str,
        kind: ProviderKind,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE user_provider_preferences SET is_default = FALSE
            WHERE organization_id = $1 AND subject = $2 AND kind <> $3 AND is_default
            "#,
            organization_id.0,
            subject,
            kind.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        sqlx::query!(
            r#"
            UPDATE user_provider_preferences SET is_default = TRUE
            WHERE organization_id = $1 AND subject = $2 AND kind = $3
            "#,
            organization_id.0,
            subject,
            kind.as_str(),
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }
}
