CREATE TABLE execution_checkpoints (
    run_id UUID NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
    seq INTEGER NOT NULL CHECK (seq >= 1),
    tool TEXT NOT NULL CHECK (char_length(tool) BETWEEN 1 AND 40),
    files TEXT[] NOT NULL DEFAULT '{}',
    insertions INTEGER NOT NULL CHECK (insertions >= 0),
    deletions INTEGER NOT NULL CHECK (deletions >= 0),
    patch TEXT NOT NULL CHECK (octet_length(patch) <= 262144),
    truncated BOOLEAN NOT NULL DEFAULT FALSE,
    sha256 TEXT NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (run_id, seq)
);
