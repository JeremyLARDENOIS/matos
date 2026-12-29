DROP INDEX card_attachments_free;
DROP INDEX card_attachments_message;

ALTER TABLE card_attachments
    DROP CONSTRAINT card_attachments_one_home,
    DROP COLUMN message_id;

CREATE INDEX card_attachments_free ON card_attachments (created_at)
    WHERE card_id IS NULL;
