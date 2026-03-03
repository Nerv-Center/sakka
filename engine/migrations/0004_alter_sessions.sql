-- Add user association to sessions.
-- Nullable: existing sessions pre-date user accounts.
-- Foreign key enforcement requires PRAGMA foreign_keys = ON at runtime.
ALTER TABLE sessions ADD COLUMN user_id INTEGER REFERENCES users(id);
