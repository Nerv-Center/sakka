CREATE TABLE content_references (
    key TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('space','category','post','page')),
    owner_key TEXT NOT NULL DEFAULT '',
    category TEXT NOT NULL DEFAULT '',
    slug TEXT NOT NULL,
    state BIGINT NOT NULL DEFAULT 0 CHECK(state IN (0,1,2))
);
CREATE UNIQUE INDEX content_reference_address
    ON content_references(kind,owner_key,category,slug) WHERE state=0;
CREATE UNIQUE INDEX content_reference_trash
    ON content_references(kind,owner_key,category,slug) WHERE state=1;
CREATE INDEX content_references_owner ON content_references(owner_key,state,key);

ALTER TABLE categories DROP CONSTRAINT categories_space_fkey;
ALTER TABLE categories ADD CONSTRAINT categories_space_fkey
    FOREIGN KEY(space) REFERENCES spaces(slug) ON DELETE CASCADE ON UPDATE CASCADE;
ALTER TABLE post_shares DROP CONSTRAINT post_shares_space_slug_category_slug_post_slug_fkey;
ALTER TABLE post_shares ADD CONSTRAINT post_shares_space_slug_category_slug_post_slug_fkey
    FOREIGN KEY(space_slug,category_slug,post_slug) REFERENCES posts(space,category,slug) ON DELETE CASCADE ON UPDATE CASCADE;
