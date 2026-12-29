DROP TRIGGER IF EXISTS budget_reservations_release_only ON budget_reservations;
DROP FUNCTION IF EXISTS budget_reservation_release_only();
DROP TRIGGER IF EXISTS budget_reservations_check ON budget_reservations;
DROP FUNCTION IF EXISTS budget_reserve_check();
DROP FUNCTION IF EXISTS budget_limit_micros(UUID, TIMESTAMPTZ);
DROP FUNCTION IF EXISTS budget_spend(UUID, UUID, TIMESTAMPTZ);
DROP FUNCTION IF EXISTS budget_month_start(TIMESTAMPTZ);
DROP TABLE IF EXISTS budget_alerts;
DROP TABLE IF EXISTS budget_overrides;
DROP TABLE IF EXISTS budget_reservations;

DELETE FROM inbox_items WHERE kind = 'budget';
ALTER TABLE inbox_items
    DROP CONSTRAINT inbox_items_kind_check,
    ADD CONSTRAINT inbox_items_kind_check
        CHECK (kind IN ('approval', 'run', 'card', 'source', 'routine'));

ALTER TABLE run_steps DROP COLUMN IF EXISTS price_estimated;

UPDATE runs SET status = 'cancelled', finished_at = COALESCE(finished_at, now()) WHERE status = 'paused';
DROP INDEX IF EXISTS runs_one_active_execution;
CREATE UNIQUE INDEX runs_one_active_execution
    ON runs (card_id)
    WHERE card_id IS NOT NULL AND status IN ('queued', 'running');
ALTER TABLE runs
    DROP COLUMN IF EXISTS paused_reason,
    DROP CONSTRAINT runs_status_check,
    ADD CONSTRAINT runs_status_check
        CHECK (status IN ('queued', 'running', 'succeeded', 'failed', 'cancelled'));
