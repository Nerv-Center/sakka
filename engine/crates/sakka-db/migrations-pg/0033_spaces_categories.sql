-- Spaces table: replaces _space.toml files
CREATE TABLE spaces (
    slug               TEXT    NOT NULL PRIMARY KEY,
    name               TEXT    NOT NULL,
    description        TEXT,
    theme              TEXT,
    space_type         TEXT    NOT NULL DEFAULT 'blog',
    layout             TEXT,
    sections_json      TEXT,   -- JSON array of section objects (nullable = use layout preset)
    cover              TEXT,
    cover_display      TEXT    DEFAULT 'dominant',
    visibility         TEXT    NOT NULL DEFAULT 'public',
    default_visibility TEXT,
    default_license    TEXT,
    sort_order         INTEGER NOT NULL DEFAULT 0,
    created_at         BIGINT  NOT NULL DEFAULT (EXTRACT(EPOCH FROM NOW())::BIGINT)
);

-- Categories table: replaces _category.toml files
CREATE TABLE categories (
    space       TEXT    NOT NULL REFERENCES spaces(slug) ON DELETE CASCADE,
    slug        TEXT    NOT NULL,
    name        TEXT    NOT NULL,
    description TEXT,
    icon        TEXT,
    color       TEXT,
    sort_order  INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (space, slug)
);

CREATE INDEX categories_space ON categories(space);
