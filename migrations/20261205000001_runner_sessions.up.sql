-- The runners that announced themselves on `runner.events`. Global for now:
-- a single-user local setup has one organization and its own machines.
CREATE TABLE runners (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    harnesses JSONB NOT NULL DEFAULT '[]'::jsonb,
    labels JSONB NOT NULL DEFAULT '[]'::jsonb,
    heartbeat_secs INT NOT NULL CHECK (heartbeat_secs > 0),
    last_seen_at TIMESTAMPTZ NOT NULL
);

-- A card worked on by an agent on one runner: its workspace, its branch and
-- its CLI session live on that runner from the first turn to the last.
CREATE TABLE sessions (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    card_id UUID NOT NULL REFERENCES cards (id) ON DELETE CASCADE,
    agent_id UUID NOT NULL REFERENCES agents (id) ON DELETE CASCADE,
    runner_id TEXT NOT NULL REFERENCES runners (id),
    harness TEXT NOT NULL CHECK (harness IN ('claude', 'codex')),
    cli_session_id TEXT,
    branch TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('active', 'closed', 'lost')),
    created_at TIMESTAMPTZ NOT NULL,
    last_turn_at TIMESTAMPTZ
);

CREATE UNIQUE INDEX sessions_one_active ON sessions (card_id, agent_id)
    WHERE status = 'active';
CREATE INDEX sessions_organization ON sessions (organization_id, created_at);

-- A run with a session is a turn of that session, taken by its runner; the
-- older paths leave it empty.
ALTER TABLE runs ADD COLUMN session_id UUID REFERENCES sessions (id) ON DELETE SET NULL;
CREATE INDEX runs_session ON runs (session_id) WHERE session_id IS NOT NULL;
