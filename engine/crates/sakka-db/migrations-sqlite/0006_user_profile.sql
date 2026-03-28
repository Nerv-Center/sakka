ALTER TABLE users ADD COLUMN display_name TEXT;
ALTER TABLE users ADD COLUMN email        TEXT;
-- SQLite ALTER TABLE ADD COLUMN does not support UNIQUE constraints;
-- a partial unique index on non-NULL values achieves the same guarantee.
CREATE UNIQUE INDEX users_email ON users(email) WHERE email IS NOT NULL;
