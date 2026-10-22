-- Spaces stored before visibility was checked can hold a value other than
-- public, unlisted or private, such as a hand-written "Private" or "members".
-- The engine reads a different-case spelling of one of the three as that
-- value and anything else as private, so store exactly that. lower() changes
-- ASCII letters only, the same comparison the engine makes. Spaces are not
-- re-read from _space.toml once they exist, so no file needs a resync.
UPDATE spaces
SET visibility = lower(visibility)
WHERE visibility NOT IN ('public', 'unlisted', 'private')
  AND lower(visibility) IN ('public', 'unlisted', 'private');

UPDATE spaces
SET visibility = 'private'
WHERE visibility NOT IN ('public', 'unlisted', 'private');
