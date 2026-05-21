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
    shared_at     BIGINT  NOT NULL DEFAULT (EXTRACT(EPOCH FROM NOW())::BIGINT),
    PRIMARY KEY (space_slug, category_slug, post_slug, user_id),
    FOREIGN KEY (space_slug, category_slug, post_slug)
        REFERENCES posts(space, category, slug) ON DELETE CASCADE
);
CREATE INDEX post_shares_user ON post_shares(user_id);

-- space_permissions.role: update DEFAULT to 'reader' to match the locked
-- RBAC model (reader | author | editor | space-admin). The column is
-- unconstrained TEXT so existing rows are unaffected; only new rows
-- inserted without an explicit role will default to 'reader'.
ALTER TABLE space_permissions ALTER COLUMN role SET DEFAULT 'reader';
