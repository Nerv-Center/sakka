-- Add user association to sessions.
-- Nullable: existing sessions pre-date user accounts.
ALTER TABLE sessions ADD COLUMN user_id BIGINT REFERENCES users(id);
