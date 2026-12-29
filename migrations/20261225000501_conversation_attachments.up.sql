ALTER TABLE card_attachments
    ADD COLUMN message_id UUID REFERENCES conversation_messages (id) ON DELETE CASCADE,
    ADD CONSTRAINT card_attachments_one_home CHECK (card_id IS NULL OR message_id IS NULL);

CREATE INDEX card_attachments_message ON card_attachments (message_id)
    WHERE message_id IS NOT NULL;

DROP INDEX card_attachments_free;
CREATE INDEX card_attachments_free ON card_attachments (created_at)
    WHERE card_id IS NULL AND message_id IS NULL;
