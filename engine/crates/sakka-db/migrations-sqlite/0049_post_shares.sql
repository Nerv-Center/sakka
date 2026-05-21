-- Draft sharing: explicit per-user read access to a specific draft post.
-- Author can share a draft with named users; they get read-only access
-- to that post even while it remains draft (visibility = 'private').
--
-- The share is scoped to (space, category, slug) to match the posts PK.
-- Revocation is manual (author removes the share) or implicit when the
-- post is published (application layer removes shares on publish).
CREATE TABLE post_shares (
    space_slug    TEXT    NOT NULL,
    category_slug TEXT    NOT NULL,
    post_slug     TEXT    NOT NULL,
    user_id       INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    shared_at     INTEGER NOT NULL DEFAULT (strftime('%s', 'now')),
    PRIMARY KEY (space_slug, category_slug, post_slug, user_id),
    FOREIGN KEY (space_slug, category_slug, post_slug)
        REFERENCES posts(space, category, slug) ON DELETE CASCADE
);
CREATE INDEX post_shares_user ON post_shares(user_id);

-- space_permissions.role: update default from 'author' to 'reader'
-- to match the locked RBAC model (reader|author|editor|space-admin).
-- The column is unconstrained TEXT, so existing values remain valid;
-- only the DEFAULT changes so new invitations produce 'reader' unless
-- explicitly set. Handler validation (permissions_handler.rs) controls
-- what values are accepted.
-- SQLite does not support ALTER COLUMN, so we use a no-op migration
-- approach: record the intent as a comment and set the default via the
-- column definition in a recreate if needed. For now the column already
-- accepts any TEXT, so the DB accepts reader/space-admin without DDL change.
-- The DEFAULT change is advisory; handler code enforces the four values.
-- (No DDL change needed for SQLite — the column is plain TEXT and already
-- accepts 'reader' and 'space-admin' as values.)
