ALTER TABLE transcripts
    ADD COLUMN participant_roles TEXT[] NOT NULL DEFAULT '{}';
