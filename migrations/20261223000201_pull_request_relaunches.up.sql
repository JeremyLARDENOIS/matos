-- GitHub deliveries already handled: a redelivery does nothing.
CREATE TABLE github_webhook_deliveries (
    delivery_id TEXT PRIMARY KEY CHECK (char_length(delivery_id) BETWEEN 1 AND 100),
    event TEXT NOT NULL,
    received_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX github_webhook_deliveries_received ON github_webhook_deliveries (received_at);

-- The automatic relaunches of the agent of a card for one of its pull requests.
CREATE TABLE pull_request_relaunches (
    organization_id UUID NOT NULL REFERENCES organizations (id),
    card_id UUID NOT NULL REFERENCES cards (id) ON DELETE CASCADE,
    repository TEXT NOT NULL,
    pull_number BIGINT NOT NULL CHECK (pull_number > 0),
    automatic_attempts INTEGER NOT NULL DEFAULT 0 CHECK (automatic_attempts >= 0),
    last_relaunch_at TIMESTAMPTZ,
    handed_back_at TIMESTAMPTZ,
    updated_at TIMESTAMPTZ NOT NULL,
    PRIMARY KEY (organization_id, card_id, repository, pull_number)
);
