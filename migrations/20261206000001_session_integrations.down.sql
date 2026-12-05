ALTER TABLE sessions
    DROP COLUMN IF EXISTS integration_reason,
    DROP COLUMN IF EXISTS integration_url,
    DROP COLUMN IF EXISTS integrated_at,
    DROP COLUMN IF EXISTS integration_ok,
    DROP COLUMN IF EXISTS integration_target,
    DROP COLUMN IF EXISTS integration_mode,
    DROP COLUMN IF EXISTS integration_requested_at,
    DROP COLUMN IF EXISTS integration_id;
