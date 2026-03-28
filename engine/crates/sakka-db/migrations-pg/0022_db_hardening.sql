-- DB hardening: indexes, cascades, and passkey cred_id column.

-- #3: Missing indexes on hot query columns.
CREATE INDEX IF NOT EXISTS sessions_user_id ON sessions(user_id);
CREATE INDEX IF NOT EXISTS posts_visibility ON posts(visibility);
CREATE INDEX IF NOT EXISTS posts_space_cat  ON posts(space, category);

-- users.username already has a UNIQUE constraint (implicit index).

-- #5: Store passkey cred_id as a hex-encoded indexed column.
-- Avoids O(N) deserialize-and-scan in find_row_id_by_cred_id.
ALTER TABLE passkeys ADD COLUMN cred_id TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS passkeys_cred_id ON passkeys(cred_id);

-- #6: Add ON DELETE CASCADE to sessions.user_id.
-- PostgreSQL supports ALTER TABLE ADD/DROP CONSTRAINT natively.
ALTER TABLE sessions DROP CONSTRAINT IF EXISTS sessions_user_id_fkey;
ALTER TABLE sessions
    ADD CONSTRAINT sessions_user_id_fkey
    FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE;

CREATE INDEX IF NOT EXISTS sessions_expires     ON sessions(expires_at);
CREATE INDEX IF NOT EXISTS sessions_user_id_new ON sessions(user_id);
