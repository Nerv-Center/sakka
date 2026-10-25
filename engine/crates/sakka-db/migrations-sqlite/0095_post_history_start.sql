-- Older rows have no verified creation revision and remain fail closed.
ALTER TABLE posts ADD COLUMN history_start_oid TEXT;
