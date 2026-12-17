-- The account's username and id when the row was written. Deleting an
-- account sets the row's user_id to NULL; these stay, so the row still names
-- who acted. account_id has no foreign key: account ids are never reused, so
-- it names one account even after a later account takes the same username.
-- Rows of accounts deleted before this migration keep neither.
ALTER TABLE audit_log ADD COLUMN username TEXT;
ALTER TABLE audit_log ADD COLUMN account_id INTEGER;
UPDATE audit_log
SET username = (SELECT users.username FROM users WHERE users.id = audit_log.user_id),
    account_id = user_id
WHERE user_id IS NOT NULL;
