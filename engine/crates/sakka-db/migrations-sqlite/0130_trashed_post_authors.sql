-- The author of a post in the trash. Trashing a post deletes its posts
-- row, so its author is kept here under the post's reference key until
-- the post is restored or deleted for good.
CREATE TABLE trashed_post_authors (
    reference_key TEXT PRIMARY KEY NOT NULL,
    author_id     INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE
);
