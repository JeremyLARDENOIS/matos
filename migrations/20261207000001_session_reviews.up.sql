-- A review of a session's work by another agent: a turn of the session (its
-- run, on the same runner and working copy) whose verdict goes back to the
-- author. A run is a review when it has a row here; the others are the
-- author's turns.
CREATE TABLE session_reviews (
    run_id UUID PRIMARY KEY REFERENCES runs (id) ON DELETE CASCADE,
    session_id UUID NOT NULL REFERENCES sessions (id) ON DELETE CASCADE,
    harness TEXT NOT NULL CHECK (harness IN ('claude', 'codex')),
    -- The reviewer runs on the author's own CLI.
    reduced_independence BOOLEAN NOT NULL,
    -- Started by the loop rather than by a person.
    automatic BOOLEAN NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    finished_at TIMESTAMPTZ,
    -- The commit reviewed.
    head TEXT,
    -- Empty with `failure` when the review gave no verdict.
    verdict TEXT CHECK (verdict IN ('approved', 'changes_requested')),
    summary TEXT,
    objections JSONB NOT NULL DEFAULT '[]'::jsonb,
    criteria JSONB NOT NULL DEFAULT '[]'::jsonb,
    failure TEXT
);

CREATE INDEX session_reviews_session ON session_reviews (session_id, created_at);

-- Where the session's review loop stands; empty while it is not running.
ALTER TABLE sessions
    ADD COLUMN review_state TEXT CHECK (review_state IN (
        'reviewing', 'correcting', 'approved', 'changes_requested', 'human_review',
        'waiting_decision'
    )),
    ADD COLUMN review_rounds INT NOT NULL DEFAULT 0 CHECK (review_rounds >= 0),
    ADD COLUMN review_reason TEXT;
