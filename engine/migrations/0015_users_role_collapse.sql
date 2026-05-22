-- Collapse users.role from 5-tier to 2-tier (admin | user).
--
-- SQLite does not support ALTER COLUMN SET DEFAULT or ADD CONSTRAINT
-- with CHECK on existing columns, so we:
--   1. Remap all non-admin roles to 'user' in-place.
--   2. Recreate the table with the new DEFAULT and CHECK constraint
--      via the SQLite 12-step ALTER TABLE workaround.
--
-- Safe to run multiple times: the UPDATE is a no-op when all non-admin
-- rows already hold 'user'; the FOREIGN KEY recreation is idempotent.

-- 1. Remap legacy roles.
UPDATE users
SET    role = 'user'
WHERE  role NOT IN ('admin');

-- 2. Recreate the table with the updated DEFAULT and a CHECK constraint.
--    SQLite column-level CHECK via CREATE TABLE (applied to new inserts).
CREATE TABLE users_new (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    username      TEXT    NOT NULL UNIQUE,
    password_hash TEXT    NOT NULL,
    role          TEXT    NOT NULL DEFAULT 'user' CHECK (role IN ('admin', 'user')),
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL,
    display_name  TEXT,
    email         TEXT,
    post_access   BLOB
);

-- 3. Copy rows.
INSERT INTO users_new
    (id, username, password_hash, role, created_at, updated_at,
     display_name, email, post_access)
SELECT id, username, password_hash, role, created_at, updated_at,
       display_name, email, post_access
FROM   users;

-- 4. Drop old table and rename.
DROP TABLE users;
ALTER TABLE users_new RENAME TO users;

-- 5. Rebuild dependent indexes.
--    The UNIQUE constraint on username is inline in CREATE TABLE (step 2).
--    Recreate the partial unique index on email (from migration 0006).
CREATE UNIQUE INDEX IF NOT EXISTS users_email ON users(email) WHERE email IS NOT NULL;
