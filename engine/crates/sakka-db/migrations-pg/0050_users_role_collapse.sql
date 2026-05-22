-- Collapse users.role from 5-tier to 2-tier (admin | user).
--
-- Locked RBAC model: system tier is binary. The roles moderator, editor,
-- author, and viewer are legacy; editorial nuance belongs to the per-space
-- role stored in space_permissions.
--
-- Safe to run multiple times: UPDATE ... WHERE role NOT IN ('admin') is a
-- no-op when all non-admin rows already hold 'user'.

-- 1. Remap all non-admin roles to 'user'.
UPDATE users
SET    role = 'user'
WHERE  role NOT IN ('admin');

-- 2. Update the default so new sign-ups get 'user' rather than 'author'.
ALTER TABLE users ALTER COLUMN role SET DEFAULT 'user';

-- 3. Add a CHECK constraint so the column is formally constrained from now on.
--    Use a conditional DROP so re-running the migration is safe.
ALTER TABLE users
    DROP CONSTRAINT IF EXISTS users_role_check;
ALTER TABLE users
    ADD CONSTRAINT users_role_check CHECK (role IN ('admin', 'user'));
