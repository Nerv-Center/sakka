ALTER TABLE media ADD COLUMN is_private INTEGER NOT NULL DEFAULT 0;
CREATE INDEX media_is_private ON media(is_private) WHERE is_private = 1;
