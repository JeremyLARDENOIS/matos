ALTER TABLE provider_credentials
    DROP CONSTRAINT provider_credentials_pkey,
    ADD COLUMN id UUID NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN label TEXT NOT NULL DEFAULT '',
    ADD COLUMN priority SMALLINT NOT NULL DEFAULT 0 CHECK (priority BETWEEN 0 AND 100),
    ADD COLUMN enabled BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN cooldown_until TIMESTAMPTZ,
    ADD COLUMN last_used_at TIMESTAMPTZ,
    ADD PRIMARY KEY (id);
ALTER TABLE provider_credentials ALTER COLUMN id DROP DEFAULT;
CREATE INDEX provider_credentials_scope ON provider_credentials (organization_id, kind);

CREATE TABLE user_provider_preferences (
    organization_id UUID NOT NULL REFERENCES organizations (id),
    subject TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('anthropic', 'mistral', 'openai', 'google', 'openai_compatible')),
    default_model TEXT NOT NULL CHECK (default_model <> ''),
    is_default BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY (organization_id, subject, kind)
);

CREATE UNIQUE INDEX user_provider_preferences_one_default
    ON user_provider_preferences (organization_id, subject)
    WHERE is_default;

INSERT INTO user_provider_preferences (organization_id, subject, kind, default_model, is_default)
SELECT organization_id, subject, kind, default_model, is_default
FROM user_provider_credentials;

DROP INDEX user_provider_credentials_one_default;

ALTER TABLE user_provider_credentials
    DROP CONSTRAINT user_provider_credentials_pkey,
    DROP COLUMN default_model,
    DROP COLUMN is_default,
    ADD COLUMN id UUID NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN label TEXT NOT NULL DEFAULT '',
    ADD COLUMN priority SMALLINT NOT NULL DEFAULT 0 CHECK (priority BETWEEN 0 AND 100),
    ADD COLUMN enabled BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN cooldown_until TIMESTAMPTZ,
    ADD COLUMN last_used_at TIMESTAMPTZ,
    ADD PRIMARY KEY (id);
ALTER TABLE user_provider_credentials ALTER COLUMN id DROP DEFAULT;
CREATE INDEX user_provider_credentials_scope
    ON user_provider_credentials (organization_id, subject, kind);

CREATE TABLE provider_routing (
    organization_id UUID NOT NULL REFERENCES organizations (id),
    subject TEXT,
    kind TEXT NOT NULL CHECK (kind IN ('anthropic', 'mistral', 'openai', 'google', 'openai_compatible')),
    strategy TEXT NOT NULL CHECK (strategy IN ('priority', 'round_robin'))
);

CREATE UNIQUE INDEX provider_routing_organization
    ON provider_routing (organization_id, kind)
    WHERE subject IS NULL;

CREATE UNIQUE INDEX provider_routing_member
    ON provider_routing (organization_id, subject, kind)
    WHERE subject IS NOT NULL;

ALTER TABLE run_steps
    ADD COLUMN provider_key_id UUID,
    ADD COLUMN skipped_keys JSONB;
