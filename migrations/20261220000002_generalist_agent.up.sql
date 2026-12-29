ALTER TABLE agents ADD COLUMN generalist BOOLEAN NOT NULL DEFAULT FALSE;

CREATE UNIQUE INDEX agents_one_generalist ON agents (organization_id) WHERE generalist;
