ALTER TABLE attachment_readings
    ALTER COLUMN pages DROP NOT NULL,
    ADD COLUMN voices INTEGER,
    ADD CONSTRAINT attachment_readings_one_extent CHECK (num_nonnulls(pages, voices) = 1);
