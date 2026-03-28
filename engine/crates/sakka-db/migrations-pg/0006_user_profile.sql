ALTER TABLE users ADD COLUMN display_name TEXT;
ALTER TABLE users ADD COLUMN email        TEXT;
-- PostgreSQL supports partial unique indexes natively.
CREATE UNIQUE INDEX users_email ON users(email) WHERE email IS NOT NULL;
