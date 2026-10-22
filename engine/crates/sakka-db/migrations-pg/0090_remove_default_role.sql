-- Self-registered accounts are always regular users, so the `default_role`
-- setting was removed. Delete its row, whether 0009 seeded it or an admin
-- saved it, so no database keeps a value nothing reads.
DELETE FROM settings WHERE key = 'default_role';
