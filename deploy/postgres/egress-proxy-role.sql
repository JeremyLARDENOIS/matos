DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'matos_egress_proxy') THEN
        CREATE ROLE matos_egress_proxy LOGIN;
    END IF;
END
$$;

GRANT USAGE ON SCHEMA public TO matos_egress_proxy;

REVOKE ALL ON ALL TABLES IN SCHEMA public FROM matos_egress_proxy;

GRANT SELECT ON task_grants, provider_credentials, user_provider_credentials, provider_routing,
    github_installations, github_apps, github_user_connections, github_personal_tokens
    TO matos_egress_proxy;

GRANT INSERT (organization_id, run_id, seq, estimate_micros) ON budget_reservations
    TO matos_egress_proxy;
GRANT SELECT (id, status, actual_micros), UPDATE (actual_micros) ON budget_reservations
    TO matos_egress_proxy;
GRANT SELECT (organization_id, provider, model, input_per_mtok_micros, output_per_mtok_micros)
    ON model_prices TO matos_egress_proxy;

GRANT UPDATE (cooldown_until) ON provider_credentials, user_provider_credentials TO matos_egress_proxy;
GRANT SELECT (organization_id, run_id, kind, provider_key_id), UPDATE (provider_key_id)
    ON run_steps TO matos_egress_proxy;
