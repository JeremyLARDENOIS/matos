ALTER TABLE organizations
    ADD COLUMN currency TEXT NOT NULL DEFAULT 'USD'
        CHECK (currency IN ('USD', 'EUR', 'GBP', 'CHF', 'CAD')),
    ADD COLUMN usd_rate NUMERIC(18, 6) NOT NULL DEFAULT 1
        CHECK (usd_rate > 0),
    ADD COLUMN usd_rate_updated_at TIMESTAMPTZ;
