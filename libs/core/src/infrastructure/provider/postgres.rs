use chrono::{DateTime, Utc};
use matos_common::{CoreError, OrganizationId, ProviderKeyId, RunId};
use matos_macros::repository;
use uuid::Uuid;

use crate::{
    domain::{
        agent::SecretToken,
        provider::{
            KeyPriority, KeyScope, ModelAssignments, ProviderKey, ProviderKind, RoutingStrategy,
            ports::{ModelAssignmentRepository, ProviderKeyRepository},
            price::{ModelPrice, ModelPriceRepository},
        },
        run::step::Pricing,
    },
    infrastructure::{
        crypto::{Sealed, SecretCipher},
        postgres::{SharedTx, map_sqlx_error},
    },
};

const MISSING_KEY: &str = "SECRETS_KEY is not configured";

/// Keys of both scopes: `provider_credentials` holds the organization's,
/// `user_provider_credentials` the members'. A key id is unique across both.
pub struct PgProviderKeyRepository<'tx, 'c> {
    tx: SharedTx<'tx>,
    cipher: Option<&'c SecretCipher>,
}

impl<'tx, 'c> PgProviderKeyRepository<'tx, 'c> {
    pub fn new(tx: &SharedTx<'tx>, cipher: Option<&'c SecretCipher>) -> Self {
        Self {
            tx: tx.clone(),
            cipher,
        }
    }

    fn cipher(&self) -> Result<&'c SecretCipher, CoreError> {
        self.cipher
            .ok_or_else(|| CoreError::Internal(MISSING_KEY.into()))
    }
}

fn binding(organization_id: OrganizationId, scope: &KeyScope, kind: ProviderKind) -> Vec<u8> {
    match scope {
        KeyScope::Organization => format!("{organization_id}/{}", kind.as_str()),
        KeyScope::Member { subject } => {
            format!("user/{organization_id}/{subject}/{}", kind.as_str())
        }
    }
    .into_bytes()
}

struct KeyRow {
    id: Uuid,
    subject: Option<String>,
    kind: String,
    label: String,
    nonce: Vec<u8>,
    ciphertext: Vec<u8>,
    base_url: Option<String>,
    preview: String,
    priority: i16,
    enabled: bool,
    cooldown_until: Option<DateTime<Utc>>,
    last_used_at: Option<DateTime<Utc>>,
    created_by: String,
    updated_at: DateTime<Utc>,
}

fn unseal(
    cipher: Option<&SecretCipher>,
    organization_id: OrganizationId,
    row: KeyRow,
) -> Result<ProviderKey, CoreError> {
    let cipher = cipher.ok_or_else(|| CoreError::Internal(MISSING_KEY.into()))?;
    let kind = ProviderKind::try_from(row.kind.as_str())?;
    let scope = row
        .subject
        .map_or(KeyScope::Organization, |subject| KeyScope::Member {
            subject,
        });
    let plaintext = cipher.open(
        &Sealed {
            nonce: row.nonce,
            ciphertext: row.ciphertext,
        },
        &binding(organization_id, &scope, kind),
    )?;
    let secret = String::from_utf8(plaintext)
        .map_err(|_| CoreError::Internal("a stored provider key is not text".into()))?;
    Ok(ProviderKey {
        id: ProviderKeyId(row.id),
        organization_id,
        scope,
        kind,
        label: row.label,
        secret: SecretToken::new(secret),
        base_url: row.base_url,
        preview: row.preview,
        priority: KeyPriority::try_from(i64::from(row.priority))?,
        enabled: row.enabled,
        cooldown_until: row.cooldown_until,
        last_used_at: row.last_used_at,
        created_by: row.created_by,
        updated_at: row.updated_at,
    })
}

impl ProviderKeyRepository for PgProviderKeyRepository<'_, '_> {
    async fn list(
        &mut self,
        organization_id: OrganizationId,
        scope: &KeyScope,
        kind: Option<ProviderKind>,
    ) -> Result<Vec<ProviderKey>, CoreError> {
        let cipher = self.cipher;
        let kind = kind.map(ProviderKind::as_str);
        let mut tx = self.tx.lock().await;
        let rows = match scope {
            KeyScope::Organization => {
                sqlx::query_as!(
                    KeyRow,
                    r#"
                    SELECT id, NULL::text AS "subject?", kind, label, nonce, ciphertext, base_url,
                           preview, priority, enabled, cooldown_until, last_used_at, created_by,
                           updated_at
                    FROM provider_credentials
                    WHERE organization_id = $1 AND ($2::text IS NULL OR kind = $2)
                    ORDER BY priority, id
                    "#,
                    organization_id.0,
                    kind,
                )
                .fetch_all(&mut ***tx)
                .await
            }
            KeyScope::Member { subject } => {
                sqlx::query_as!(
                    KeyRow,
                    r#"
                    SELECT id, subject AS "subject?", kind, label, nonce, ciphertext, base_url,
                           key_preview AS preview, priority, enabled, cooldown_until,
                           last_used_at, subject AS "created_by!", updated_at
                    FROM user_provider_credentials
                    WHERE organization_id = $1 AND subject = $2 AND ($3::text IS NULL OR kind = $3)
                    ORDER BY priority, id
                    "#,
                    organization_id.0,
                    subject,
                    kind,
                )
                .fetch_all(&mut ***tx)
                .await
            }
        }
        .map_err(map_sqlx_error)?;
        rows.into_iter()
            .map(|row| unseal(cipher, organization_id, row))
            .collect()
    }

    async fn find(
        &mut self,
        organization_id: OrganizationId,
        id: ProviderKeyId,
    ) -> Result<Option<ProviderKey>, CoreError> {
        let cipher = self.cipher;
        let mut tx = self.tx.lock().await;
        let organization = sqlx::query_as!(
            KeyRow,
            r#"
            SELECT id, NULL::text AS "subject?", kind, label, nonce, ciphertext, base_url,
                   preview, priority, enabled, cooldown_until, last_used_at, created_by,
                   updated_at
            FROM provider_credentials
            WHERE organization_id = $1 AND id = $2
            "#,
            organization_id.0,
            id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        let row = match organization {
            Some(row) => Some(row),
            None => sqlx::query_as!(
                KeyRow,
                r#"
                SELECT id, subject AS "subject?", kind, label, nonce, ciphertext, base_url,
                       key_preview AS preview, priority, enabled, cooldown_until,
                       last_used_at, subject AS "created_by!", updated_at
                FROM user_provider_credentials
                WHERE organization_id = $1 AND id = $2
                "#,
                organization_id.0,
                id.0,
            )
            .fetch_optional(&mut ***tx)
            .await
            .map_err(map_sqlx_error)?,
        };
        row.map(|row| unseal(cipher, organization_id, row))
            .transpose()
    }

    async fn insert(&mut self, key: &ProviderKey) -> Result<(), CoreError> {
        let sealed = self.cipher()?.seal(
            key.secret.expose().as_bytes(),
            &binding(key.organization_id, &key.scope, key.kind),
        )?;
        let priority = i16::from(key.priority.get());
        let mut tx = self.tx.lock().await;
        match &key.scope {
            KeyScope::Organization => {
                sqlx::query!(
                    r#"
                    INSERT INTO provider_credentials
                        (id, organization_id, kind, label, nonce, ciphertext, base_url, preview,
                         priority, enabled, cooldown_until, last_used_at, created_by, updated_at)
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
                    "#,
                    key.id.0,
                    key.organization_id.0,
                    key.kind.as_str(),
                    key.label,
                    sealed.nonce,
                    sealed.ciphertext,
                    key.base_url,
                    key.preview,
                    priority,
                    key.enabled,
                    key.cooldown_until,
                    key.last_used_at,
                    key.created_by,
                    key.updated_at,
                )
                .execute(&mut ***tx)
                .await
            }
            KeyScope::Member { subject } => {
                sqlx::query!(
                    r#"
                    INSERT INTO user_provider_credentials
                        (id, organization_id, subject, kind, label, nonce, ciphertext, key_preview,
                         base_url, priority, enabled, cooldown_until, last_used_at, created_at,
                         updated_at)
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $14)
                    "#,
                    key.id.0,
                    key.organization_id.0,
                    subject,
                    key.kind.as_str(),
                    key.label,
                    sealed.nonce,
                    sealed.ciphertext,
                    key.preview,
                    key.base_url,
                    priority,
                    key.enabled,
                    key.cooldown_until,
                    key.last_used_at,
                    key.updated_at,
                )
                .execute(&mut ***tx)
                .await
            }
        }
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn update(&mut self, key: &ProviderKey) -> Result<(), CoreError> {
        let sealed = self.cipher()?.seal(
            key.secret.expose().as_bytes(),
            &binding(key.organization_id, &key.scope, key.kind),
        )?;
        let priority = i16::from(key.priority.get());
        let mut tx = self.tx.lock().await;
        let changed = match &key.scope {
            KeyScope::Organization => {
                sqlx::query!(
                    r#"
                    UPDATE provider_credentials
                    SET label = $3, nonce = $4, ciphertext = $5, base_url = $6, preview = $7,
                        priority = $8, enabled = $9, updated_at = $10
                    WHERE organization_id = $1 AND id = $2
                    "#,
                    key.organization_id.0,
                    key.id.0,
                    key.label,
                    sealed.nonce,
                    sealed.ciphertext,
                    key.base_url,
                    key.preview,
                    priority,
                    key.enabled,
                    key.updated_at,
                )
                .execute(&mut ***tx)
                .await
            }
            KeyScope::Member { .. } => {
                sqlx::query!(
                    r#"
                    UPDATE user_provider_credentials
                    SET label = $3, nonce = $4, ciphertext = $5, base_url = $6, key_preview = $7,
                        priority = $8, enabled = $9, updated_at = $10
                    WHERE organization_id = $1 AND id = $2
                    "#,
                    key.organization_id.0,
                    key.id.0,
                    key.label,
                    sealed.nonce,
                    sealed.ciphertext,
                    key.base_url,
                    key.preview,
                    priority,
                    key.enabled,
                    key.updated_at,
                )
                .execute(&mut ***tx)
                .await
            }
        }
        .map_err(map_sqlx_error)?;
        if changed.rows_affected() == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    async fn delete(
        &mut self,
        organization_id: OrganizationId,
        id: ProviderKeyId,
    ) -> Result<bool, CoreError> {
        let mut tx = self.tx.lock().await;
        let organization = sqlx::query!(
            "DELETE FROM provider_credentials WHERE organization_id = $1 AND id = $2",
            organization_id.0,
            id.0,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if organization.rows_affected() > 0 {
            return Ok(true);
        }
        sqlx::query!(
            "DELETE FROM user_provider_credentials WHERE organization_id = $1 AND id = $2",
            organization_id.0,
            id.0,
        )
        .execute(&mut ***tx)
        .await
        .map(|done| done.rows_affected() > 0)
        .map_err(map_sqlx_error)
    }

    async fn strategy(
        &mut self,
        organization_id: OrganizationId,
        scope: &KeyScope,
        kind: ProviderKind,
    ) -> Result<RoutingStrategy, CoreError> {
        let subject = match scope {
            KeyScope::Organization => None,
            KeyScope::Member { subject } => Some(subject.as_str()),
        };
        let mut tx = self.tx.lock().await;
        let stored = sqlx::query_scalar!(
            r#"
            SELECT strategy FROM provider_routing
            WHERE organization_id = $1 AND subject IS NOT DISTINCT FROM $2 AND kind = $3
            "#,
            organization_id.0,
            subject,
            kind.as_str(),
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        stored
            .map(|strategy| RoutingStrategy::try_from(strategy.as_str()))
            .transpose()
            .map(Option::unwrap_or_default)
    }

    async fn set_strategy(
        &mut self,
        organization_id: OrganizationId,
        scope: &KeyScope,
        kind: ProviderKind,
        strategy: RoutingStrategy,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        match scope {
            KeyScope::Organization => {
                sqlx::query!(
                    r#"
                    INSERT INTO provider_routing (organization_id, subject, kind, strategy)
                    VALUES ($1, NULL, $2, $3)
                    ON CONFLICT (organization_id, kind) WHERE subject IS NULL
                    DO UPDATE SET strategy = EXCLUDED.strategy
                    "#,
                    organization_id.0,
                    kind.as_str(),
                    strategy.as_str(),
                )
                .execute(&mut ***tx)
                .await
            }
            KeyScope::Member { subject } => {
                sqlx::query!(
                    r#"
                    INSERT INTO provider_routing (organization_id, subject, kind, strategy)
                    VALUES ($1, $2, $3, $4)
                    ON CONFLICT (organization_id, subject, kind) WHERE subject IS NOT NULL
                    DO UPDATE SET strategy = EXCLUDED.strategy
                    "#,
                    organization_id.0,
                    subject,
                    kind.as_str(),
                    strategy.as_str(),
                )
                .execute(&mut ***tx)
                .await
            }
        }
        .map(|_| ())
        .map_err(map_sqlx_error)
    }

    async fn cool_down(
        &mut self,
        organization_id: OrganizationId,
        id: ProviderKeyId,
        until: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let organization = sqlx::query!(
            "UPDATE provider_credentials SET cooldown_until = $3 WHERE organization_id = $1 AND id = $2",
            organization_id.0,
            id.0,
            until,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if organization.rows_affected() > 0 {
            return Ok(());
        }
        let member = sqlx::query!(
            "UPDATE user_provider_credentials SET cooldown_until = $3 WHERE organization_id = $1 AND id = $2",
            organization_id.0,
            id.0,
            until,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if member.rows_affected() == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    async fn mark_used(
        &mut self,
        organization_id: OrganizationId,
        id: ProviderKeyId,
        at: DateTime<Utc>,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        let organization = sqlx::query!(
            "UPDATE provider_credentials SET last_used_at = $3 WHERE organization_id = $1 AND id = $2",
            organization_id.0,
            id.0,
            at,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if organization.rows_affected() > 0 {
            return Ok(());
        }
        let member = sqlx::query!(
            "UPDATE user_provider_credentials SET last_used_at = $3 WHERE organization_id = $1 AND id = $2",
            organization_id.0,
            id.0,
            at,
        )
        .execute(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        if member.rows_affected() == 0 {
            return Err(CoreError::NotFound);
        }
        Ok(())
    }

    async fn record_executor_key(
        &mut self,
        organization_id: OrganizationId,
        run_id: RunId,
        key: ProviderKeyId,
    ) -> Result<(), CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            UPDATE run_steps SET provider_key_id = $3
            WHERE organization_id = $1 AND run_id = $2 AND kind = 'execute'
              AND provider_key_id IS DISTINCT FROM $3
            "#,
            organization_id.0,
            run_id.0,
            key.0,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }
}

#[repository(domain = ModelAssignment, backend = Postgres)]
pub struct PgModelAssignmentRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgModelAssignmentRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl ModelAssignmentRepository for PgModelAssignmentRepository<'_> {
    async fn get(
        &mut self,
        organization_id: OrganizationId,
    ) -> Result<Option<ModelAssignments>, CoreError> {
        let mut tx = self.tx.lock().await;
        let stored = sqlx::query_scalar!(
            "SELECT assignments FROM model_assignments WHERE organization_id = $1",
            organization_id.0,
        )
        .fetch_optional(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?;
        stored
            .map(|value| {
                serde_json::from_value(value).map_err(|error| {
                    CoreError::Internal(format!("stored model assignments: {error}"))
                })
            })
            .transpose()
    }

    async fn put(
        &mut self,
        organization_id: OrganizationId,
        assignments: &ModelAssignments,
        updated_by: &str,
    ) -> Result<(), CoreError> {
        let value = serde_json::to_value(assignments)
            .map_err(|error| CoreError::Internal(format!("encoding model assignments: {error}")))?;
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO model_assignments (organization_id, assignments, updated_by, updated_at)
            VALUES ($1, $2, $3, now())
            ON CONFLICT (organization_id) DO UPDATE
            SET assignments = EXCLUDED.assignments, updated_by = EXCLUDED.updated_by,
                updated_at = EXCLUDED.updated_at
            "#,
            organization_id.0,
            value,
            updated_by,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }
}

pub struct PgModelPriceRepository<'tx> {
    tx: SharedTx<'tx>,
}

impl<'tx> PgModelPriceRepository<'tx> {
    pub fn new(tx: &SharedTx<'tx>) -> Self {
        Self { tx: tx.clone() }
    }
}

impl ModelPriceRepository for PgModelPriceRepository<'_> {
    async fn list(
        &mut self,
        organization_id: OrganizationId,
    ) -> Result<Vec<ModelPrice>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            SELECT provider, model, input_per_mtok_micros, output_per_mtok_micros, updated_by, updated_at
            FROM model_prices
            WHERE organization_id = $1
            ORDER BY provider, model
            "#,
            organization_id.0,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(|row| {
            Ok(ModelPrice {
                provider: ProviderKind::try_from(row.provider.as_str())?,
                model: row.model,
                input_per_mtok_micros: u64::try_from(row.input_per_mtok_micros).unwrap_or_default(),
                output_per_mtok_micros: u64::try_from(row.output_per_mtok_micros)
                    .unwrap_or_default(),
                updated_by: row.updated_by,
                updated_at: row.updated_at,
            })
        })
        .collect()
    }

    async fn pricing(
        &mut self,
        organization_id: OrganizationId,
    ) -> Result<Vec<(ProviderKind, String, Pricing)>, CoreError> {
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            SELECT provider, model, input_per_mtok_micros, output_per_mtok_micros
            FROM model_prices
            WHERE organization_id = $1
            "#,
            organization_id.0,
        )
        .fetch_all(&mut ***tx)
        .await
        .map_err(map_sqlx_error)?
        .into_iter()
        .map(|row| {
            Ok((
                ProviderKind::try_from(row.provider.as_str())?,
                row.model,
                Pricing {
                    input_per_million_micros: u64::try_from(row.input_per_mtok_micros)
                        .unwrap_or_default(),
                    output_per_million_micros: u64::try_from(row.output_per_mtok_micros)
                        .unwrap_or_default(),
                },
            ))
        })
        .collect()
    }

    async fn put(
        &mut self,
        organization_id: OrganizationId,
        price: &ModelPrice,
    ) -> Result<(), CoreError> {
        let input = i64::try_from(price.input_per_mtok_micros).unwrap_or(i64::MAX);
        let output = i64::try_from(price.output_per_mtok_micros).unwrap_or(i64::MAX);
        let mut tx = self.tx.lock().await;
        sqlx::query!(
            r#"
            INSERT INTO model_prices (organization_id, provider, model, input_per_mtok_micros,
                                      output_per_mtok_micros, updated_by, updated_at)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            ON CONFLICT (organization_id, provider, model)
            DO UPDATE SET input_per_mtok_micros = EXCLUDED.input_per_mtok_micros,
                          output_per_mtok_micros = EXCLUDED.output_per_mtok_micros,
                          updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at
            "#,
            organization_id.0,
            price.provider.as_str(),
            price.model,
            input,
            output,
            price.updated_by,
            price.updated_at,
        )
        .execute(&mut ***tx)
        .await
        .map(|_| ())
        .map_err(map_sqlx_error)
    }
}
