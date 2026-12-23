-- When a scheduled post's author lost access: the account was disabled or
-- deleted, or lost its write role in the post's space. A publication time
-- later than this does not publish the post.
ALTER TABLE posts ADD COLUMN access_lost_at INTEGER;

-- An open investigation ends when its post changes. Recording that the author
-- lost access changes nothing in the post.
DROP TRIGGER investigation_posts_update;
CREATE TRIGGER investigation_posts_update AFTER UPDATE ON posts
WHEN NOT (OLD.access_lost_at IS NULL AND NEW.access_lost_at IS NOT NULL) BEGIN
    INSERT INTO investigation_versions(key,revision) SELECT 'post:' || OLD.space || '/' || OLD.category || '/' || OLD.slug,1 WHERE ('post:' || OLD.space || '/' || OLD.category || '/' || OLD.slug) <> ('post:' || NEW.space || '/' || NEW.category || '/' || NEW.slug)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    INSERT INTO investigation_versions(key,revision) VALUES('post:' || NEW.space || '/' || NEW.category || '/' || NEW.slug,1)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;

-- A trashed post keeps the mark for its restore, also when its author's
-- account is deleted meanwhile.
CREATE TABLE trashed_post_authors_new (
    reference_key  TEXT PRIMARY KEY NOT NULL,
    author_id      INTEGER REFERENCES users(id) ON DELETE SET NULL,
    access_lost_at INTEGER
);
INSERT INTO trashed_post_authors_new (reference_key, author_id)
    SELECT reference_key, author_id FROM trashed_post_authors;
DROP TABLE trashed_post_authors;
ALTER TABLE trashed_post_authors_new RENAME TO trashed_post_authors;

-- Authors without access now lost it now: a time that has passed keeps its
-- post public, and a later one is blocked. A draft has no schedule.
UPDATE posts SET access_lost_at = CAST(strftime('%s','now') AS INTEGER)
WHERE draft = FALSE AND author_id IS NOT NULL
  AND publish_at IS NOT NULL AND publish_at <> ''
  AND NOT EXISTS (
    SELECT 1 FROM users u JOIN space_permissions g ON g.user_id = u.id
    WHERE u.id = posts.author_id AND u.disabled = FALSE
      AND g.space_slug = posts.space
      AND g.role IN ('author', 'editor', 'space-admin'));

UPDATE trashed_post_authors SET access_lost_at = CAST(strftime('%s','now') AS INTEGER)
WHERE NOT EXISTS (
    SELECT 1 FROM users u
    JOIN space_permissions g ON g.user_id = u.id
    JOIN content_references home ON home.kind = 'space' AND home.slug = g.space_slug
    JOIN content_references post ON post.owner_key = home.key
    WHERE u.id = trashed_post_authors.author_id AND u.disabled = FALSE
      AND post.key = trashed_post_authors.reference_key
      AND g.role IN ('author', 'editor', 'space-admin'));

UPDATE post_document_schedules SET state = 'blocked'
WHERE state = 'waiting'
  AND NOT EXISTS (
    SELECT 1 FROM users u
    JOIN space_permissions g ON g.user_id = u.id
    JOIN post_document_heads h ON h.space = g.space_slug
    WHERE u.id = post_document_schedules.requested_by AND u.disabled = FALSE
      AND h.post_id = post_document_schedules.post_id
      AND g.role IN ('author', 'editor', 'space-admin'));
