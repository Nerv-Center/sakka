-- DB hardening: indexes, cascades, and passkey cred_id column.

-- #3: Missing indexes on hot query columns.
CREATE INDEX IF NOT EXISTS sessions_user_id   ON sessions(user_id);
CREATE INDEX IF NOT EXISTS posts_visibility    ON posts(visibility);
CREATE INDEX IF NOT EXISTS posts_space_cat     ON posts(space, category);

-- users.username already has a UNIQUE constraint (implicit index).

-- #5: Store passkey cred_id as a hex-encoded indexed column.
-- Avoids O(N) deserialize-and-scan in find_row_id_by_cred_id.
ALTER TABLE passkeys ADD COLUMN cred_id TEXT;
CREATE UNIQUE INDEX IF NOT EXISTS passkeys_cred_id ON passkeys(cred_id);

-- #6: Recreate sessions table with ON DELETE CASCADE.
-- SQLite ALTER TABLE cannot add/modify constraints, so we must migrate.
CREATE TABLE sessions_new (
    token      TEXT    PRIMARY KEY,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    user_id    INTEGER REFERENCES users(id) ON DELETE CASCADE
);
INSERT INTO sessions_new SELECT token, created_at, expires_at, user_id FROM sessions;
DROP TABLE sessions;
ALTER TABLE sessions_new RENAME TO sessions;
CREATE INDEX sessions_expires ON sessions(expires_at);
CREATE INDEX sessions_user_id_new ON sessions(user_id);
