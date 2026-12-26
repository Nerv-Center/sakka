-- When the author of a scheduled post, or the account that set its publication
-- time, lost access: the account was disabled or deleted, or lost its write
-- role in the post's space. A publication time later than this does not
-- publish the post.
ALTER TABLE posts ADD COLUMN access_lost_at INTEGER;

-- The account that made publish_at count: it set or confirmed the time, or
-- turned the draft off while the time was still to come. Empty without a time,
-- for a draft, and for a time that came from a file or with the instance token.
ALTER TABLE posts ADD COLUMN scheduled_by INTEGER REFERENCES users(id) ON DELETE SET NULL;

-- An open investigation ends when its post changes. Recording the loss of access,
-- or the end of the account that set the time, changes nothing in the post.
DROP TRIGGER investigation_posts_update;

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

-- A waiting time belongs to its author until somebody sets another: nobody
-- recorded who set it, and the author may write in another space than the post
-- is moved to.
UPDATE posts SET scheduled_by = author_id
WHERE draft = FALSE AND author_id IS NOT NULL AND access_lost_at IS NULL
  AND publish_at IS NOT NULL AND publish_at <> '';

CREATE TRIGGER investigation_posts_update AFTER UPDATE ON posts
WHEN NOT (OLD.access_lost_at IS NULL AND NEW.access_lost_at IS NOT NULL)
 AND NOT (OLD.scheduled_by IS NOT NULL AND NEW.scheduled_by IS NULL
          AND OLD.publish_at IS NEW.publish_at AND OLD.draft = NEW.draft) BEGIN
    INSERT INTO investigation_versions(key,revision) SELECT 'post:' || OLD.space || '/' || OLD.category || '/' || OLD.slug,1 WHERE ('post:' || OLD.space || '/' || OLD.category || '/' || OLD.slug) <> ('post:' || NEW.space || '/' || NEW.category || '/' || NEW.slug)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
    INSERT INTO investigation_versions(key,revision) VALUES('post:' || NEW.space || '/' || NEW.category || '/' || NEW.slug,1)
    ON CONFLICT(key) DO UPDATE SET revision=investigation_versions.revision+1;
END;

-- A trashed post keeps both for its restore, the mark also when its author's
-- account is deleted meanwhile. An ordinary draft gets no mark in the trash; for
-- a post that is there already nobody knows, so draft is empty and the restore
-- decides it from the file.
CREATE TABLE trashed_post_authors_new (
    reference_key  TEXT PRIMARY KEY NOT NULL,
    author_id      INTEGER REFERENCES users(id) ON DELETE SET NULL,
    access_lost_at INTEGER,
    scheduled_by   INTEGER REFERENCES users(id) ON DELETE SET NULL,
    draft          BOOLEAN
);
INSERT INTO trashed_post_authors_new (reference_key, author_id)
    SELECT reference_key, author_id FROM trashed_post_authors;
DROP TABLE trashed_post_authors;
ALTER TABLE trashed_post_authors_new RENAME TO trashed_post_authors;

-- The same for a post in the trash.
UPDATE trashed_post_authors SET access_lost_at = CAST(strftime('%s','now') AS INTEGER)
WHERE NOT EXISTS (
    SELECT 1 FROM users u
    JOIN space_permissions g ON g.user_id = u.id
    JOIN content_references home ON home.kind = 'space' AND home.slug = g.space_slug
    JOIN content_references post ON post.owner_key = home.key
    WHERE u.id = trashed_post_authors.author_id AND u.disabled = FALSE
      AND post.key = trashed_post_authors.reference_key
      AND g.role IN ('author', 'editor', 'space-admin'));
UPDATE trashed_post_authors SET scheduled_by = author_id
WHERE author_id IS NOT NULL AND access_lost_at IS NULL;

-- A schedule of the new editor needs the access of the account that asked for
-- it and of the owner of the post, whose id stays when the account is deleted.
UPDATE post_document_schedules SET state = 'blocked'
WHERE state = 'waiting' AND EXISTS (
    SELECT 1 FROM post_document_heads h
    WHERE h.post_id = post_document_schedules.post_id
      AND (NOT EXISTS (
            SELECT 1 FROM users u JOIN space_permissions g ON g.user_id = u.id
            WHERE u.id = post_document_schedules.requested_by AND u.disabled = FALSE
              AND g.space_slug = h.space
              AND g.role IN ('author', 'editor', 'space-admin'))
        OR (h.owner_id IS NOT NULL AND NOT EXISTS (
            SELECT 1 FROM users u JOIN space_permissions g ON g.user_id = u.id
            WHERE u.id = h.owner_id AND u.disabled = FALSE
              AND g.space_slug = h.space
              AND g.role IN ('author', 'editor', 'space-admin')))));
