ALTER TABLE task_grants ADD COLUMN provider_key_ids UUID[] NOT NULL DEFAULT '{}';
