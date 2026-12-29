DROP TABLE IF EXISTS model_prices;

DELETE FROM budgets WHERE member_subject IS NOT NULL;

DROP FUNCTION IF EXISTS budget_spend(UUID, UUID, TIMESTAMPTZ, TEXT);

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
            SELECT sum(c.cost_micros)
            FROM conversation_costs c
            WHERE p_agent IS NULL
              AND c.organization_id = p_org
              AND c.created_at >= budget_month_start(p_month)
              AND c.created_at < ((budget_month_start(p_month) AT TIME ZONE 'UTC') + INTERVAL '1 month') AT TIME ZONE 'UTC'
        ), 0)
        + COALESCE((
            SELECT sum(g.cost_micros)
            FROM card_routings g
            WHERE p_agent IS NULL
              AND g.organization_id = p_org
              AND g.created_at >= budget_month_start(p_month)
              AND g.created_at < ((budget_month_start(p_month) AT TIME ZONE 'UTC') + INTERVAL '1 month') AT TIME ZONE 'UTC'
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
    v_holder_organization UUID;
    v_month TIMESTAMPTZ;
    v_budget RECORD;
BEGIN
    IF NEW.run_id IS NOT NULL THEN
        SELECT organization_id INTO v_holder_organization FROM runs WHERE id = NEW.run_id;
    ELSIF NEW.conversation_id IS NOT NULL THEN
        SELECT organization_id INTO v_holder_organization FROM conversations WHERE id = NEW.conversation_id;
    ELSE
        SELECT organization_id INTO v_holder_organization FROM cards WHERE id = NEW.card_id;
    END IF;
    IF v_holder_organization IS DISTINCT FROM NEW.organization_id THEN
        RAISE EXCEPTION 'the holder does not belong to the reservation organization'
            USING ERRCODE = 'check_violation';
    END IF;
    NEW.created_at := now();
    NEW.agent_id := (SELECT t.agent_id FROM agent_tasks t WHERE NEW.run_id IS NOT NULL AND t.run_id = NEW.run_id);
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
        OR NEW.conversation_id IS DISTINCT FROM OLD.conversation_id
        OR NEW.card_id IS DISTINCT FROM OLD.card_id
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

DROP INDEX IF EXISTS runs_initiator;
DROP INDEX IF EXISTS budget_reservations_member;
ALTER TABLE budget_reservations
    DROP COLUMN IF EXISTS actual_micros,
    DROP COLUMN IF EXISTS member_subject;

DROP INDEX IF EXISTS budgets_member_scope;
DROP INDEX IF EXISTS budgets_organization_scope;
CREATE UNIQUE INDEX budgets_organization_scope
    ON budgets (organization_id) WHERE agent_id IS NULL;
ALTER TABLE budgets
    DROP CONSTRAINT IF EXISTS budgets_one_scope,
    DROP COLUMN IF EXISTS member_subject;
