DROP INDEX routine_runs_unreplied;
ALTER TABLE routine_runs
    DROP COLUMN reply_error,
    DROP COLUMN replied_at,
    DROP COLUMN reply_attempts,
    DROP COLUMN reply_claimed_at;
