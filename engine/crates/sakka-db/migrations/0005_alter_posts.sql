-- Add author tracking to posts.
-- Nullable: existing posts pre-date user accounts; author assigned on first login migration.
-- Foreign key enforcement requires PRAGMA foreign_keys = ON at runtime.
ALTER TABLE posts ADD COLUMN author_id INTEGER REFERENCES users(id);
