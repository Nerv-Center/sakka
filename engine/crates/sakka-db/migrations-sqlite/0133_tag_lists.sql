-- Tag lists: each list is a Ribotag vocabulary (kinds, groups, tags, names,
-- aliases, implications) kept in sakka's own tables, owned by the instance
-- (owner_space NULL) or by one space, offered to spaces and added by them.
-- Ids use AUTOINCREMENT so an id is never given out again after a delete:
-- an editor still showing a deleted tag must not reach a new one.
--
-- owner_space has no ON DELETE action: deleting a space first hands the
-- lists it owns to the instance or deletes them.
CREATE TABLE tag_lists (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    name           TEXT NOT NULL,
    icon           TEXT NOT NULL DEFAULT 'tag-group',
    owner_space    TEXT REFERENCES spaces(slug) ON UPDATE CASCADE,
    builtin        TEXT UNIQUE,
    offered_to_all INTEGER NOT NULL DEFAULT 0 CHECK (offered_to_all IN (0, 1)),
    revision       INTEGER NOT NULL DEFAULT 0,
    created_at     INTEGER NOT NULL,
    updated_at     INTEGER NOT NULL,
    CHECK (owner_space IS NULL OR offered_to_all = 0)
);
CREATE INDEX tag_lists_by_owner ON tag_lists(owner_space);

CREATE TABLE tag_list_offers (
    list_id INTEGER NOT NULL REFERENCES tag_lists(id) ON DELETE CASCADE,
    space   TEXT NOT NULL REFERENCES spaces(slug) ON DELETE CASCADE ON UPDATE CASCADE,
    PRIMARY KEY (list_id, space)
);
CREATE INDEX tag_list_offers_by_space ON tag_list_offers(space);

CREATE TABLE tag_list_attachments (
    list_id  INTEGER NOT NULL REFERENCES tag_lists(id) ON DELETE CASCADE,
    space    TEXT NOT NULL REFERENCES spaces(slug) ON DELETE CASCADE ON UPDATE CASCADE,
    added_at INTEGER NOT NULL,
    added_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    PRIMARY KEY (list_id, space)
);
CREATE INDEX tag_list_attachments_by_space ON tag_list_attachments(space);

-- Every row's kind, group and tag belong to its own list: the composite
-- foreign keys on (x_id, list_id) refuse a reference into another list.
CREATE TABLE tag_kinds (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    list_id     INTEGER NOT NULL REFERENCES tag_lists(id) ON DELETE CASCADE,
    key         TEXT NOT NULL,
    sort        INTEGER NOT NULL,
    cardinality TEXT NOT NULL CHECK (cardinality IN ('one', 'many')),
    hue         TEXT NOT NULL CHECK (hue IN ('grey', 'blue', 'violet', 'pink', 'red', 'amber', 'green', 'teal')),
    UNIQUE (list_id, key),
    UNIQUE (id, list_id)
);

CREATE TABLE tag_kind_names (
    kind_id INTEGER NOT NULL REFERENCES tag_kinds(id) ON DELETE CASCADE,
    locale  TEXT NOT NULL,
    name    TEXT NOT NULL,
    PRIMARY KEY (kind_id, locale)
);

CREATE TABLE tag_groups (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    list_id   INTEGER NOT NULL REFERENCES tag_lists(id) ON DELETE CASCADE,
    kind_id   INTEGER NOT NULL,
    parent_id INTEGER,
    key       TEXT NOT NULL,
    sort      INTEGER NOT NULL,
    UNIQUE (list_id, key),
    UNIQUE (id, list_id),
    FOREIGN KEY (kind_id, list_id) REFERENCES tag_kinds(id, list_id) ON DELETE CASCADE,
    FOREIGN KEY (parent_id, list_id) REFERENCES tag_groups(id, list_id)
);
CREATE INDEX tag_groups_by_kind ON tag_groups(kind_id);
CREATE INDEX tag_groups_by_parent ON tag_groups(parent_id);

CREATE TABLE tag_group_names (
    group_id INTEGER NOT NULL REFERENCES tag_groups(id) ON DELETE CASCADE,
    locale   TEXT NOT NULL,
    name     TEXT NOT NULL,
    PRIMARY KEY (group_id, locale)
);

-- UNIQUE (id, list_id) is also the target of media_tags' foreign key, which
-- keeps a media tag's list the list its tag belongs to.
CREATE TABLE list_tags (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    list_id      INTEGER NOT NULL REFERENCES tag_lists(id) ON DELETE CASCADE,
    kind_id      INTEGER NOT NULL,
    group_id     INTEGER NOT NULL,
    group_origin TEXT NOT NULL CHECK (group_origin IN ('observed', 'auto', 'seed', 'curated')),
    canonical    TEXT NOT NULL,
    UNIQUE (kind_id, canonical),
    UNIQUE (id, list_id),
    FOREIGN KEY (kind_id, list_id) REFERENCES tag_kinds(id, list_id) ON DELETE CASCADE,
    FOREIGN KEY (group_id, list_id) REFERENCES tag_groups(id, list_id)
);
CREATE INDEX list_tags_by_list ON list_tags(list_id);
CREATE INDEX list_tags_by_group ON list_tags(group_id);

CREATE TABLE list_tag_names (
    tag_id INTEGER NOT NULL REFERENCES list_tags(id) ON DELETE CASCADE,
    locale TEXT NOT NULL,
    name   TEXT NOT NULL,
    origin TEXT NOT NULL CHECK (origin IN ('observed', 'auto', 'seed', 'curated')),
    PRIMARY KEY (tag_id, locale)
);

CREATE TABLE list_tag_other_names (
    tag_id INTEGER NOT NULL REFERENCES list_tags(id) ON DELETE CASCADE,
    locale TEXT NOT NULL,
    name   TEXT NOT NULL,
    origin TEXT NOT NULL CHECK (origin IN ('observed', 'auto', 'seed', 'curated')),
    PRIMARY KEY (tag_id, locale, name)
);

CREATE TABLE list_tag_aliases (
    list_id INTEGER NOT NULL REFERENCES tag_lists(id) ON DELETE CASCADE,
    scheme  TEXT NOT NULL,
    key     TEXT NOT NULL,
    tag_id  INTEGER NOT NULL,
    origin  TEXT NOT NULL CHECK (origin IN ('observed', 'auto', 'seed', 'curated')),
    PRIMARY KEY (list_id, scheme, key),
    FOREIGN KEY (tag_id, list_id) REFERENCES list_tags(id, list_id) ON DELETE CASCADE
);
CREATE INDEX list_tag_aliases_by_tag ON list_tag_aliases(tag_id);

CREATE TABLE list_tag_implications (
    tag_id         INTEGER NOT NULL REFERENCES list_tags(id) ON DELETE CASCADE,
    implies_tag_id INTEGER NOT NULL REFERENCES list_tags(id) ON DELETE CASCADE,
    PRIMARY KEY (tag_id, implies_tag_id)
);
CREATE INDEX list_tag_implications_by_implied ON list_tag_implications(implies_tag_id);

-- Tags on media files. list_id is the tag's own list, which the composite
-- foreign key enforces; reads filter a file's tags by it. space is the
-- file's space folder by the rule of media_scope::scoped_prefix: NULL for
-- a root file, a _meta/ file or a nested path. Counts per space read it
-- instead of the filenames.
CREATE TABLE media_tags (
    filename TEXT NOT NULL REFERENCES media(filename) ON DELETE CASCADE,
    tag_id   INTEGER NOT NULL,
    list_id  INTEGER NOT NULL REFERENCES tag_lists(id) ON DELETE CASCADE,
    space    TEXT GENERATED ALWAYS AS (
        CASE
            WHEN instr(filename, '/') > 1
             AND substr(filename, 1, 1) <> '_'
             AND substr(filename, 1, instr(filename, '/') - 1) NOT GLOB '*[^A-Za-z0-9_-]*'
             AND substr(filename, instr(filename, '/') + 1) <> ''
             AND substr(filename, instr(filename, '/') + 1, 1) <> '.'
             AND substr(filename, instr(filename, '/') + 1) NOT GLOB '*[/\]*'
             AND instr(filename, char(0)) = 0
            THEN substr(filename, 1, instr(filename, '/') - 1)
        END
    ) STORED,
    added_at INTEGER NOT NULL,
    added_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    PRIMARY KEY (filename, tag_id),
    FOREIGN KEY (tag_id, list_id) REFERENCES list_tags(id, list_id) ON DELETE CASCADE
);
CREATE INDEX media_tags_by_tag ON media_tags(tag_id, space);
CREATE INDEX media_tags_by_list ON media_tags(list_id, space);
