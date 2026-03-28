-- Per-user space access control.
-- If a user has ANY row here, they are restricted to those spaces.
-- If they have no rows, their global role applies to all spaces.
-- Admin role ignores this table entirely.
CREATE TABLE space_permissions (
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    space_slug TEXT    NOT NULL,
    role       TEXT    NOT NULL DEFAULT 'author',
    PRIMARY KEY (user_id, space_slug)
);
CREATE INDEX space_permissions_space ON space_permissions(space_slug);
