-- A session's branch integrated by its runner, on request: by pull request
-- or by a direct push to a target branch. The request waits in
-- `integration_id` until the runner answers with the same id; the outcome
-- stays on the session.
ALTER TABLE sessions
    ADD COLUMN integration_id UUID,
    ADD COLUMN integration_requested_at TIMESTAMPTZ,
    ADD COLUMN integration_mode TEXT CHECK (integration_mode IN ('pull_request', 'direct')),
    ADD COLUMN integration_target TEXT,
    ADD COLUMN integration_ok BOOLEAN,
    ADD COLUMN integrated_at TIMESTAMPTZ,
    ADD COLUMN integration_url TEXT,
    ADD COLUMN integration_reason TEXT;
