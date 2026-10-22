-- Posts indexed before visibility was checked can hold a value other than
-- public, unlisted or private, such as an empty string from a cleared editor
-- field or a hand-written "Private" or "members". The engine reads such a
-- value as private, so store that. Clearing the file time makes the startup
-- sync re-read each of these post files and store the visibility its content
-- reads, so a hand-written "Public" ends up public again.
UPDATE posts
SET visibility = 'private', file_mtime = 0
WHERE visibility NOT IN ('public', 'unlisted', 'private');
