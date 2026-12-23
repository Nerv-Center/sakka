-- The storage that holds the files of a claimed name. Empty for a name that
-- was claimed before this column existed.
ALTER TABLE media_uploads ADD COLUMN backend TEXT;
