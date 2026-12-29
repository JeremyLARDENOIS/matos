ALTER TABLE budgets
    ADD COLUMN member_subject TEXT CHECK (char_length(member_subject) BETWEEN 1 AND 255),
    ADD CONSTRAINT budgets_one_scope CHECK (agent_id IS NULL OR member_subject IS NULL);

DROP INDEX budgets_organization_scope;
CREATE UNIQUE INDEX budgets_organization_scope
    ON budgets (organization_id) WHERE agent_id IS NULL AND member_subject IS NULL;
CREATE UNIQUE INDEX budgets_member_scope
    ON budgets (organization_id, member_subject) WHERE member_subject IS NOT NULL;

ALTER TABLE budget_reservations
    ADD COLUMN member_subject TEXT,
    ADD COLUMN actual_micros BIGINT CHECK (actual_micros >= 0);

ALTER TABLE budget_reservations DISABLE TRIGGER budget_reservations_release_only;
UPDATE budget_reservations r
SET member_subject = COALESCE(
    (SELECT u.initiated_by FROM runs u WHERE u.id = r.run_id),
    (SELECT c.owner_subject FROM conversations c WHERE c.id = r.conversation_id)
);
ALTER TABLE budget_reservations ENABLE TRIGGER budget_reservations_release_only;

CREATE INDEX budget_reservations_member
    ON budget_reservations (organization_id, member_subject, created_at)
    WHERE status = 'reserved';

CREATE INDEX runs_initiator ON runs (organization_id, initiated_by);

DROP FUNCTION budget_spend(UUID, UUID, TIMESTAMPTZ);

CREATE FUNCTION budget_spend(p_org UUID, p_agent UUID, p_month TIMESTAMPTZ, p_member TEXT DEFAULT NULL)
    RETURNS BIGINT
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
              AND (p_member IS NULL
                   OR s.run_id IN (SELECT u.id FROM runs u
                                   WHERE u.organization_id = p_org AND u.initiated_by = p_member))
        ), 0)
        + COALESCE((
            SELECT sum(c.cost_micros)
            FROM conversation_costs c
            WHERE p_agent IS NULL
              AND c.organization_id = p_org
              AND c.created_at >= budget_month_start(p_month)
              AND c.created_at < ((budget_month_start(p_month) AT TIME ZONE 'UTC') + INTERVAL '1 month') AT TIME ZONE 'UTC'
              AND (p_member IS NULL OR c.owner_subject = p_member)
        ), 0)
        + COALESCE((
            SELECT sum(g.cost_micros)
            FROM card_routings g
            WHERE p_agent IS NULL
              AND p_member IS NULL
              AND g.organization_id = p_org
              AND g.created_at >= budget_month_start(p_month)
              AND g.created_at < ((budget_month_start(p_month) AT TIME ZONE 'UTC') + INTERVAL '1 month') AT TIME ZONE 'UTC'
        ), 0)
        + COALESCE((
            SELECT sum(COALESCE(r.actual_micros, r.estimate_micros))
            FROM budget_reservations r
            WHERE r.organization_id = p_org
              AND r.status = 'reserved'
              AND r.created_at >= budget_month_start(p_month)
              AND r.created_at < ((budget_month_start(p_month) AT TIME ZONE 'UTC') + INTERVAL '1 month') AT TIME ZONE 'UTC'
              AND (p_agent IS NULL OR r.agent_id = p_agent)
              AND (p_member IS NULL OR r.member_subject = p_member)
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
        SELECT organization_id, initiated_by INTO v_holder_organization, NEW.member_subject
        FROM runs WHERE id = NEW.run_id;
    ELSIF NEW.conversation_id IS NOT NULL THEN
        SELECT organization_id, owner_subject INTO v_holder_organization, NEW.member_subject
        FROM conversations WHERE id = NEW.conversation_id;
    ELSE
        SELECT organization_id INTO v_holder_organization FROM cards WHERE id = NEW.card_id;
        NEW.member_subject := NULL;
    END IF;
    IF v_holder_organization IS DISTINCT FROM NEW.organization_id THEN
        RAISE EXCEPTION 'the holder does not belong to the reservation organization'
            USING ERRCODE = 'check_violation';
    END IF;
    NEW.created_at := now();
    NEW.actual_micros := NULL;
    NEW.agent_id := (SELECT t.agent_id FROM agent_tasks t WHERE NEW.run_id IS NOT NULL AND t.run_id = NEW.run_id);
    IF NEW.status <> 'reserved' THEN
        RETURN NEW;
    END IF;
    PERFORM pg_advisory_xact_lock(hashtextextended('budget:' || NEW.organization_id::TEXT, 0));
    v_month := budget_month_start(NEW.created_at);
    FOR v_budget IN
        SELECT b.id, b.agent_id, b.member_subject
        FROM budgets b
        WHERE b.organization_id = NEW.organization_id
          AND ((b.agent_id IS NULL AND b.member_subject IS NULL)
               OR b.agent_id = NEW.agent_id
               OR b.member_subject = NEW.member_subject)
    LOOP
        IF budget_spend(NEW.organization_id, v_budget.agent_id, v_month, v_budget.member_subject)
            + NEW.estimate_micros > budget_limit_micros(v_budget.id, NEW.created_at)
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
DECLARE
    v_settling BOOLEAN;
BEGIN
    v_settling := OLD.status = 'reserved' AND NEW.status = 'reserved'
        AND OLD.actual_micros IS NULL AND NEW.actual_micros IS NOT NULL
        AND NEW.released_at IS NOT DISTINCT FROM OLD.released_at;
    IF NOT v_settling AND (
            OLD.status = 'released' OR NEW.status <> 'released'
            OR NEW.actual_micros IS DISTINCT FROM OLD.actual_micros)
        OR NEW.organization_id IS DISTINCT FROM OLD.organization_id
        OR NEW.agent_id IS DISTINCT FROM OLD.agent_id
        OR NEW.member_subject IS DISTINCT FROM OLD.member_subject
        OR NEW.run_id IS DISTINCT FROM OLD.run_id
        OR NEW.conversation_id IS DISTINCT FROM OLD.conversation_id
        OR NEW.card_id IS DISTINCT FROM OLD.card_id
        OR NEW.seq IS DISTINCT FROM OLD.seq
        OR NEW.estimate_micros IS DISTINCT FROM OLD.estimate_micros
        OR NEW.created_at IS DISTINCT FROM OLD.created_at
    THEN
        RAISE EXCEPTION 'a reservation can only be settled or released'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;

CREATE TABLE model_prices (
    organization_id UUID NOT NULL REFERENCES organizations (id) ON DELETE CASCADE,
    provider TEXT NOT NULL CHECK (provider IN ('anthropic', 'mistral', 'openai', 'google', 'openai_compatible')),
    model TEXT NOT NULL CHECK (char_length(model) BETWEEN 1 AND 200),
    input_per_mtok_micros BIGINT NOT NULL CHECK (input_per_mtok_micros BETWEEN 0 AND 1000000000000),
    output_per_mtok_micros BIGINT NOT NULL CHECK (output_per_mtok_micros BETWEEN 0 AND 1000000000000),
    updated_by TEXT NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (organization_id, provider, model)
);
