-- The storage that holds the files of a claimed name. Empty for a name that
-- was claimed before this column existed.
ALTER TABLE media_uploads ADD COLUMN backend TEXT;

-- Whether a record that is kept for later uses of the name (retain_authority)
-- is only about versions of the file that has the name now.
ALTER TABLE media_uploads ADD COLUMN own_versions_only BOOLEAN NOT NULL DEFAULT FALSE;
