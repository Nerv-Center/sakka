-- The account's username when the row was written. Deleting an account sets
-- the row's user_id to NULL; the username stays, so the row still names who
-- acted. Rows of accounts deleted before this migration keep no name.
ALTER TABLE audit_log ADD COLUMN username TEXT;
UPDATE audit_log
SET username = (SELECT users.username FROM users WHERE users.id = audit_log.user_id)
WHERE user_id IS NOT NULL;
