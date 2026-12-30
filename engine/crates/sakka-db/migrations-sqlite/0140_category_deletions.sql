-- Background category delete jobs and the selected post slugs they carry.
-- target_space has no foreign key, so a deleted target space leaves the row for
-- the delete to stop on.
CREATE TABLE category_deletions (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    space            TEXT NOT NULL REFERENCES spaces(slug) ON DELETE CASCADE ON UPDATE CASCADE,
    category         TEXT NOT NULL,
    target_space     TEXT,
    target_category  TEXT,
    state            TEXT NOT NULL CHECK (state IN ('running', 'stopped', 'finished', 'kept')),
    phase            TEXT NOT NULL DEFAULT 'posts' CHECK (phase IN ('posts', 'records')),
    stop_reason      TEXT,
    stop_detail      TEXT,
    acting_user_id   INTEGER REFERENCES users(id) ON DELETE SET NULL,
    acting_name      TEXT NOT NULL,
    started_by       INTEGER REFERENCES users(id) ON DELETE SET NULL,
    started_at       INTEGER NOT NULL,
    moved_to_general INTEGER NOT NULL DEFAULT 0,
    moved_to_target  INTEGER NOT NULL DEFAULT 0,
    remaining        INTEGER NOT NULL DEFAULT 0,
    waiting_since    INTEGER,
    updated_at       INTEGER NOT NULL,
    ended_at         INTEGER,
    CHECK ((target_space IS NULL) = (target_category IS NULL))
);
CREATE UNIQUE INDEX category_deletions_unended ON category_deletions(space, category)
    WHERE state IN ('running', 'stopped');
CREATE INDEX category_deletions_by_state ON category_deletions(state);
CREATE TABLE category_deletion_selected (
    deletion_id INTEGER NOT NULL REFERENCES category_deletions(id) ON DELETE CASCADE,
    slug        TEXT NOT NULL,
    PRIMARY KEY (deletion_id, slug)
);
