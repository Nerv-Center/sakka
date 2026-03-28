-- Add author tracking to posts.
-- Nullable: existing posts pre-date user accounts; author assigned on first login migration.
ALTER TABLE posts ADD COLUMN author_id BIGINT REFERENCES users(id);
