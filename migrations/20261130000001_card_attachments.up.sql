ALTER TABLE organizations
    ADD COLUMN attachment_max_bytes BIGINT NOT NULL DEFAULT 10485760;

CREATE TABLE card_attachments (
    id UUID PRIMARY KEY,
    organization_id UUID NOT NULL REFERENCES organizations (id),
    card_id UUID REFERENCES cards (id) ON DELETE CASCADE,
    comment_id UUID REFERENCES card_comments (id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    media_type TEXT NOT NULL,
    size_bytes BIGINT NOT NULL,
    sha256 TEXT NOT NULL,
    storage_key TEXT NOT NULL UNIQUE,
    created_by_subject TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX card_attachments_card ON card_attachments (card_id, created_at)
    WHERE card_id IS NOT NULL;
CREATE INDEX card_attachments_comment ON card_attachments (comment_id)
    WHERE comment_id IS NOT NULL;
CREATE INDEX card_attachments_free ON card_attachments (created_at)
    WHERE card_id IS NULL;
