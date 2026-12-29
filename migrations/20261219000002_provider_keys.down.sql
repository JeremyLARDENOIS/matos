-- Restores the one-key-per-scope schema. It only succeeds while each
-- (organization, kind) and each (organization, subject, kind) holds at most one
-- key: delete the extra keys first, otherwise recreating the primary keys fails.
-- A member key with no preference row comes back with the default model
-- 'default-model', the first remaining preference keeps the default flag.
ALTER TABLE run_steps
    DROP COLUMN skipped_keys,
    DROP COLUMN provider_key_id;

DROP TABLE provider_routing;

ALTER TABLE user_provider_credentials
    ADD COLUMN default_model TEXT,
    ADD COLUMN is_default BOOLEAN NOT NULL DEFAULT FALSE;

UPDATE user_provider_credentials AS credential
SET default_model = preference.default_model,
    is_default = preference.is_default
FROM user_provider_preferences AS preference
WHERE preference.organization_id = credential.organization_id
  AND preference.subject = credential.subject
  AND preference.kind = credential.kind;

UPDATE user_provider_credentials SET default_model = 'default-model' WHERE default_model IS NULL;

ALTER TABLE user_provider_credentials
    ALTER COLUMN default_model SET NOT NULL,
    ADD CONSTRAINT user_provider_credentials_default_model_check CHECK (default_model <> '');

DROP INDEX user_provider_credentials_scope;

ALTER TABLE user_provider_credentials
    DROP COLUMN last_used_at,
    DROP COLUMN cooldown_until,
    DROP COLUMN enabled,
    DROP COLUMN priority,
    DROP COLUMN label,
    DROP COLUMN id,
    ADD PRIMARY KEY (organization_id, subject, kind);

CREATE UNIQUE INDEX user_provider_credentials_one_default
    ON user_provider_credentials (organization_id, subject)
    WHERE is_default;

DROP TABLE user_provider_preferences;

DROP INDEX provider_credentials_scope;

ALTER TABLE provider_credentials
    DROP COLUMN last_used_at,
    DROP COLUMN cooldown_until,
    DROP COLUMN enabled,
    DROP COLUMN priority,
    DROP COLUMN label,
    DROP COLUMN id,
    ADD PRIMARY KEY (organization_id, kind);
