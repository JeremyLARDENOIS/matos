-- A routine trigger can start on a GitHub event: its filters live in
-- `github_config`, and it has neither schedule nor token.
ALTER TABLE routine_triggers DROP CONSTRAINT routine_triggers_kind_check;
ALTER TABLE routine_triggers
    ADD CONSTRAINT routine_triggers_kind_check CHECK (kind IN ('planning', 'webhook', 'github'));
ALTER TABLE routine_triggers ADD COLUMN github_config JSONB;
ALTER TABLE routine_triggers DROP CONSTRAINT routine_triggers_check;
ALTER TABLE routine_triggers ADD CONSTRAINT routine_triggers_check CHECK (
    (kind = 'planning' AND frequency IS NOT NULL AND webhook_token_hash IS NULL
        AND github_config IS NULL)
    OR (kind = 'webhook' AND frequency IS NULL AND next_run_at IS NULL
        AND webhook_token_hash IS NOT NULL AND webhook_token_hint IS NOT NULL
        AND github_config IS NULL)
    OR (kind = 'github' AND frequency IS NULL AND next_run_at IS NULL
        AND webhook_token_hash IS NULL AND github_config IS NOT NULL)
);
CREATE INDEX routine_triggers_github ON routine_triggers (organization_id) WHERE kind = 'github';

-- The issue or pull request of a GitHub passage, `owner/repo#number`.
ALTER TABLE routine_runs DROP CONSTRAINT routine_runs_origin_check;
ALTER TABLE routine_runs
    ADD CONSTRAINT routine_runs_origin_check
    CHECK (origin IN ('planning', 'manual', 'webhook', 'github'));
ALTER TABLE routine_runs ADD COLUMN subject TEXT CHECK (char_length(subject) BETWEEN 3 AND 220);
CREATE INDEX routine_runs_subject ON routine_runs (routine_id, subject, started_at DESC)
    WHERE subject IS NOT NULL;

-- The GitHub deliveries that may start routines, waiting for the worker.
-- The payload is dropped once the delivery is settled.
CREATE TABLE github_routine_events (
    delivery_id TEXT PRIMARY KEY CHECK (char_length(delivery_id) BETWEEN 1 AND 100),
    event TEXT NOT NULL CHECK (event IN ('issues', 'issue_comment', 'pull_request')),
    installation_id BIGINT NOT NULL,
    payload JSONB,
    status TEXT NOT NULL CHECK (status IN ('pending', 'handled', 'ignored', 'failed')),
    reason TEXT CHECK (char_length(reason) <= 2000),
    received_at TIMESTAMPTZ NOT NULL,
    claimed_at TIMESTAMPTZ,
    settled_at TIMESTAMPTZ,
    CHECK ((status = 'pending') = (payload IS NOT NULL))
);

CREATE INDEX github_routine_events_pending ON github_routine_events (received_at)
    WHERE status = 'pending';
CREATE INDEX github_routine_events_settled ON github_routine_events (settled_at)
    WHERE status <> 'pending';
