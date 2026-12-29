-- The comment Matos posts on the issue or pull request of a GitHub passage
-- once its agent run ends: claimed by one worker at a time, tried 3 times.
ALTER TABLE routine_runs
    ADD COLUMN reply_claimed_at TIMESTAMPTZ,
    ADD COLUMN reply_attempts SMALLINT NOT NULL DEFAULT 0 CHECK (reply_attempts >= 0),
    ADD COLUMN replied_at TIMESTAMPTZ,
    ADD COLUMN reply_error TEXT CHECK (char_length(reply_error) <= 2000);

CREATE INDEX routine_runs_unreplied ON routine_runs (started_at)
    WHERE origin = 'github' AND status = 'created' AND replied_at IS NULL;
