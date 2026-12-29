ALTER TABLE runs
    DROP CONSTRAINT runs_status_check,
    ADD CONSTRAINT runs_status_check
        CHECK (status IN ('queued', 'running', 'paused', 'succeeded', 'failed', 'cancelled')),
    ADD COLUMN paused_reason TEXT;

DROP INDEX runs_one_active_execution;
CREATE UNIQUE INDEX runs_one_active_execution
    ON runs (card_id)
    WHERE card_id IS NOT NULL AND status IN ('queued', 'running', 'paused');

ALTER TABLE run_steps ADD COLUMN price_estimated BOOLEAN NOT NULL DEFAULT FALSE;

ALTER TABLE inbox_items
    DROP CONSTRAINT inbox_items_kind_check,
    ADD CONSTRAINT inbox_items_kind_check
        CHECK (kind IN ('approval', 'run', 'card', 'source', 'routine', 'budget'));

CREATE TABLE budget_reservations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organization_id UUID NOT NULL REFERENCES organizations (id),
    agent_id UUID,
    run_id UUID NOT NULL REFERENCES runs (id) ON DELETE CASCADE,
    seq INTEGER,
    estimate_micros BIGINT NOT NULL CHECK (estimate_micros >= 0),
    status TEXT NOT NULL DEFAULT 'reserved' CHECK (status IN ('reserved', 'refused', 'released')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    released_at TIMESTAMPTZ
);

CREATE INDEX budget_reservations_open
    ON budget_reservations (organization_id, created_at)
    WHERE status = 'reserved';
CREATE INDEX budget_reservations_run ON budget_reservations (run_id, seq);

CREATE TABLE budget_overrides (
    id UUID PRIMARY KEY,
    budget_id UUID NOT NULL REFERENCES budgets (id) ON DELETE CASCADE,
    extra_cents BIGINT NOT NULL CHECK (extra_cents BETWEEN 1 AND 100000000000),
    reason TEXT NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    granted_by TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX budget_overrides_budget ON budget_overrides (budget_id, expires_at);

CREATE TABLE budget_alerts (
    budget_id UUID NOT NULL REFERENCES budgets (id) ON DELETE CASCADE,
    month TIMESTAMPTZ NOT NULL,
    level SMALLINT NOT NULL CHECK (level BETWEEN 1 AND 100),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (budget_id, month, level)
);

CREATE FUNCTION budget_month_start(p_at TIMESTAMPTZ) RETURNS TIMESTAMPTZ
    LANGUAGE sql IMMUTABLE
    SET search_path = public, pg_temp
AS $$
    SELECT date_trunc('month', p_at AT TIME ZONE 'UTC') AT TIME ZONE 'UTC'
$$;

CREATE FUNCTION budget_spend(p_org UUID, p_agent UUID, p_month TIMESTAMPTZ) RETURNS BIGINT
    LANGUAGE sql VOLATILE
    SET search_path = public, pg_temp
AS $$
    SELECT (
        COALESCE((
            SELECT sum(s.cost_micros)
            FROM run_steps s
            WHERE s.organization_id = p_org
              AND s.started_at >= budget_month_start(p_month)
              AND s.started_at < ((budget_month_start(p_month) AT TIME ZONE 'UTC') + INTERVAL '1 month') AT TIME ZONE 'UTC'
              AND (p_agent IS NULL
                   OR s.run_id IN (SELECT t.run_id FROM agent_tasks t WHERE t.agent_id = p_agent))
        ), 0)
        + COALESCE((
            SELECT sum(r.estimate_micros)
            FROM budget_reservations r
            WHERE r.organization_id = p_org
              AND r.status = 'reserved'
              AND r.created_at >= budget_month_start(p_month)
              AND r.created_at < ((budget_month_start(p_month) AT TIME ZONE 'UTC') + INTERVAL '1 month') AT TIME ZONE 'UTC'
              AND (p_agent IS NULL OR r.agent_id = p_agent)
        ), 0)
    )::BIGINT
$$;

CREATE FUNCTION budget_limit_micros(p_budget UUID, p_at TIMESTAMPTZ) RETURNS BIGINT
    LANGUAGE sql VOLATILE
    SET search_path = public, pg_temp
AS $$
    SELECT ((b.monthly_limit_cents + COALESCE((
        SELECT sum(o.extra_cents)
        FROM budget_overrides o
        WHERE o.budget_id = b.id AND o.expires_at > p_at
    ), 0)) * 10000)::BIGINT
    FROM budgets b
    WHERE b.id = p_budget
$$;

CREATE FUNCTION budget_reserve_check() RETURNS TRIGGER
    LANGUAGE plpgsql SECURITY DEFINER
    SET search_path = public, pg_temp
AS $$
DECLARE
    v_run_organization UUID;
    v_month TIMESTAMPTZ;
    v_budget RECORD;
BEGIN
    SELECT organization_id INTO v_run_organization FROM runs WHERE id = NEW.run_id;
    IF v_run_organization IS DISTINCT FROM NEW.organization_id THEN
        RAISE EXCEPTION 'the run does not belong to the reservation organization'
            USING ERRCODE = 'check_violation';
    END IF;
    NEW.created_at := now();
    NEW.agent_id := (SELECT t.agent_id FROM agent_tasks t WHERE t.run_id = NEW.run_id);
    IF NEW.status <> 'reserved' THEN
        RETURN NEW;
    END IF;
    PERFORM pg_advisory_xact_lock(hashtextextended('budget:' || NEW.organization_id::TEXT, 0));
    v_month := budget_month_start(NEW.created_at);
    FOR v_budget IN
        SELECT b.id, b.agent_id
        FROM budgets b
        WHERE b.organization_id = NEW.organization_id
          AND (b.agent_id IS NULL OR b.agent_id = NEW.agent_id)
    LOOP
        IF budget_spend(NEW.organization_id, v_budget.agent_id, v_month) + NEW.estimate_micros
            > budget_limit_micros(v_budget.id, NEW.created_at)
        THEN
            NEW.status := 'refused';
            EXIT;
        END IF;
    END LOOP;
    RETURN NEW;
END
$$;

CREATE TRIGGER budget_reservations_check
    BEFORE INSERT ON budget_reservations
    FOR EACH ROW EXECUTE FUNCTION budget_reserve_check();

CREATE FUNCTION budget_reservation_release_only() RETURNS TRIGGER
    LANGUAGE plpgsql
    SET search_path = public, pg_temp
AS $$
BEGIN
    IF OLD.status = 'released' OR NEW.status <> 'released'
        OR NEW.organization_id IS DISTINCT FROM OLD.organization_id
        OR NEW.agent_id IS DISTINCT FROM OLD.agent_id
        OR NEW.run_id IS DISTINCT FROM OLD.run_id
        OR NEW.seq IS DISTINCT FROM OLD.seq
        OR NEW.estimate_micros IS DISTINCT FROM OLD.estimate_micros
        OR NEW.created_at IS DISTINCT FROM OLD.created_at
    THEN
        RAISE EXCEPTION 'a reservation can only be released'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER budget_reservations_release_only
    BEFORE UPDATE ON budget_reservations
    FOR EACH ROW EXECUTE FUNCTION budget_reservation_release_only();
