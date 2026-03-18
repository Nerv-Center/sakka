-- Track which named backend stores each media file.
ALTER TABLE media ADD COLUMN backend TEXT NOT NULL DEFAULT 'local';
