ALTER TABLE approvals ADD COLUMN expires_at TIMESTAMPTZ;

UPDATE approvals SET expires_at = created_at + interval '7 days';

ALTER TABLE approvals ALTER COLUMN expires_at SET NOT NULL;

CREATE INDEX approvals_pending_expiry ON approvals (expires_at) WHERE status = 'pending';

CREATE TABLE approval_envelopes (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations (id),
    agent_id UUID NOT NULL REFERENCES agents (id) ON DELETE CASCADE,
    member TEXT NOT NULL CHECK (char_length(member) BETWEEN 1 AND 200),
    tools TEXT[] NOT NULL CHECK (cardinality(tools) BETWEEN 1 AND 20),
    max_calls INTEGER NOT NULL CHECK (max_calls BETWEEN 1 AND 100),
    used_calls INTEGER NOT NULL DEFAULT 0 CHECK (used_calls >= 0 AND used_calls <= max_calls),
    expires_at TIMESTAMPTZ NOT NULL,
    created_by TEXT NOT NULL CHECK (char_length(created_by) BETWEEN 1 AND 200),
    created_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    revoked_by TEXT CHECK (char_length(revoked_by) BETWEEN 1 AND 200),
    CONSTRAINT approval_envelopes_lifetime CHECK (
        expires_at > created_at AND expires_at <= created_at + interval '24 hours'
    ),
    CONSTRAINT approval_envelopes_revocation CHECK ((revoked_at IS NULL) = (revoked_by IS NULL))
);

CREATE INDEX approval_envelopes_cover
    ON approval_envelopes (organization_id, agent_id, member)
    WHERE revoked_at IS NULL;

CREATE INDEX approval_envelopes_organization
    ON approval_envelopes (organization_id, created_at DESC);
