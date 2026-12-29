DELETE FROM budget_reservations WHERE conversation_id IS NOT NULL;

CREATE OR REPLACE FUNCTION budget_spend(p_org UUID, p_agent UUID, p_month TIMESTAMPTZ) RETURNS BIGINT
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

CREATE OR REPLACE FUNCTION budget_reserve_check() RETURNS TRIGGER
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

CREATE OR REPLACE FUNCTION budget_reservation_release_only() RETURNS TRIGGER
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

DROP INDEX IF EXISTS budget_reservations_conversation;
ALTER TABLE budget_reservations
    DROP CONSTRAINT IF EXISTS budget_reservations_one_holder,
    DROP COLUMN IF EXISTS conversation_id,
    ALTER COLUMN run_id SET NOT NULL;

DROP TABLE IF EXISTS conversation_costs;
