ALTER TABLE task_grants ADD COLUMN attachment_paths TEXT[] NOT NULL DEFAULT '{}';
