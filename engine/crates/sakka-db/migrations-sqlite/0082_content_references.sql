CREATE TABLE content_references (
    key TEXT PRIMARY KEY NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('space','category','post','page')),
    owner_key TEXT NOT NULL DEFAULT '',
    category TEXT NOT NULL DEFAULT '',
    slug TEXT NOT NULL,
    state INTEGER NOT NULL DEFAULT 0 CHECK(state IN (0,1,2))
);
CREATE UNIQUE INDEX content_reference_address
    ON content_references(kind,owner_key,category,slug) WHERE state=0;
CREATE UNIQUE INDEX content_reference_trash
    ON content_references(kind,owner_key,category,slug) WHERE state=1;
CREATE INDEX content_references_owner ON content_references(owner_key,state,key);

-- In-place content renames retain children and explicit draft read grants.
CREATE TABLE categories_rekey (
    space TEXT NOT NULL REFERENCES spaces(slug) ON DELETE CASCADE ON UPDATE CASCADE,
    slug TEXT NOT NULL, name TEXT NOT NULL, description TEXT, icon TEXT, color TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(space,slug)
);
INSERT INTO categories_rekey SELECT * FROM categories;
DROP TABLE categories;
ALTER TABLE categories_rekey RENAME TO categories;
CREATE INDEX categories_space ON categories(space);

CREATE TABLE post_shares_rekey (
    space_slug TEXT NOT NULL, category_slug TEXT NOT NULL, post_slug TEXT NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    shared_at INTEGER NOT NULL DEFAULT (strftime('%s','now')),
    PRIMARY KEY(space_slug,category_slug,post_slug,user_id),
    FOREIGN KEY(space_slug,category_slug,post_slug) REFERENCES posts(space,category,slug) ON DELETE CASCADE ON UPDATE CASCADE
);
INSERT INTO post_shares_rekey SELECT * FROM post_shares;
DROP TABLE post_shares;
ALTER TABLE post_shares_rekey RENAME TO post_shares;
CREATE INDEX post_shares_user ON post_shares(user_id);
