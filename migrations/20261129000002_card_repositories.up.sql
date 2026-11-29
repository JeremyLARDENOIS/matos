-- The repositories a task gives its agent access to, in the order they were picked.
ALTER TABLE cards ADD COLUMN repositories TEXT[] NOT NULL DEFAULT '{}';
