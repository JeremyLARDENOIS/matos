CREATE TABLE agent_memories (
    agent_id UUID PRIMARY KEY REFERENCES agents (id) ON DELETE CASCADE,
    organization_id UUID NOT NULL REFERENCES organizations (id),
    content TEXT NOT NULL DEFAULT '' CHECK (char_length(content) <= 8000),
    updated_by TEXT NOT NULL CHECK (char_length(updated_by) BETWEEN 1 AND 255),
    updated_at TIMESTAMPTZ NOT NULL
);
