-- Share links for private posts that may still open their post, by the id their
-- token carries. A link belongs to the account that made it and goes with it;
-- one made with the instance token has no account. Links made before this table
-- carry no id and keep the end their token names.
CREATE TABLE post_share_links (
    id         TEXT    PRIMARY KEY NOT NULL,
    created_by INTEGER REFERENCES users(id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
);
CREATE INDEX post_share_links_created_by ON post_share_links(created_by);
CREATE INDEX post_share_links_expires_at ON post_share_links(expires_at);
