DROP TABLE github_routine_events;

DELETE FROM routine_runs WHERE origin = 'github';
DROP INDEX routine_runs_subject;
ALTER TABLE routine_runs DROP COLUMN subject;
ALTER TABLE routine_runs DROP CONSTRAINT routine_runs_origin_check;
ALTER TABLE routine_runs
    ADD CONSTRAINT routine_runs_origin_check
    CHECK (origin IN ('planning', 'manual', 'webhook'));

DELETE FROM routine_triggers WHERE kind = 'github';
DROP INDEX routine_triggers_github;
ALTER TABLE routine_triggers DROP CONSTRAINT routine_triggers_check;
ALTER TABLE routine_triggers DROP COLUMN github_config;
ALTER TABLE routine_triggers ADD CONSTRAINT routine_triggers_check CHECK (
    (kind = 'planning' AND frequency IS NOT NULL AND webhook_token_hash IS NULL)
    OR (kind = 'webhook' AND frequency IS NULL AND next_run_at IS NULL
        AND webhook_token_hash IS NOT NULL AND webhook_token_hint IS NOT NULL)
);
ALTER TABLE routine_triggers DROP CONSTRAINT routine_triggers_kind_check;
ALTER TABLE routine_triggers
    ADD CONSTRAINT routine_triggers_kind_check CHECK (kind IN ('planning', 'webhook'));
