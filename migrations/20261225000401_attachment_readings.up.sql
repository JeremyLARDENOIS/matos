CREATE TABLE attachment_readings (
    attachment_id UUID PRIMARY KEY REFERENCES card_attachments (id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    pages INTEGER NOT NULL,
    provider TEXT NOT NULL,
    model TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
