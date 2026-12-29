DROP TABLE approval_envelopes;

DROP INDEX approvals_pending_expiry;

ALTER TABLE approvals DROP COLUMN expires_at;
