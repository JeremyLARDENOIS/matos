DELETE FROM attachment_readings WHERE pages IS NULL;
ALTER TABLE attachment_readings
    DROP CONSTRAINT attachment_readings_one_extent,
    DROP COLUMN voices,
    ALTER COLUMN pages SET NOT NULL;
