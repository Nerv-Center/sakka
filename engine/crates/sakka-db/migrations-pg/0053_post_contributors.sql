CREATE TABLE post_contributors (
    space         TEXT    NOT NULL,
    category      TEXT    NOT NULL,
    slug          TEXT    NOT NULL,
    identity      TEXT    NOT NULL,
    user_id       BIGINT  NULL REFERENCES users(id) ON DELETE SET NULL,
    display_name  TEXT    NULL,
    first_seen    BIGINT  NOT NULL,
    last_seen     BIGINT  NOT NULL,
    edit_count    INTEGER NOT NULL DEFAULT 1,
    PRIMARY KEY (space, category, slug, identity)
);

CREATE INDEX idx_post_contributors_identity ON post_contributors(identity);
-- Partial: lookups are WHERE user_id = ?, so NULL rows can never match.
CREATE INDEX idx_post_contributors_user_id ON post_contributors(user_id) WHERE user_id IS NOT NULL;
