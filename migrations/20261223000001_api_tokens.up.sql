CREATE TABLE api_tokens (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    member_subject TEXT NOT NULL CHECK (char_length(member_subject) BETWEEN 1 AND 255),
    name TEXT NOT NULL CHECK (char_length(name) BETWEEN 1 AND 100),
    scopes TEXT[] NOT NULL CHECK (
        cardinality(scopes) BETWEEN 1 AND 2
        AND scopes <@ ARRAY['matos:read', 'matos:write']::TEXT[]
    ),
    token_hash TEXT NOT NULL UNIQUE CHECK (token_hash ~ '^[0-9a-f]{64}$'),
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    CHECK (expires_at > created_at)
);

CREATE INDEX api_tokens_member
    ON api_tokens (organization_id, member_subject, created_at DESC)
    WHERE revoked_at IS NULL;
