CREATE TABLE sidebars (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    slug TEXT NOT NULL UNIQUE,
    draft_json TEXT NOT NULL,
    published_json TEXT,
    revision BIGINT NOT NULL DEFAULT 0,
    published_revision BIGINT
);
CREATE TABLE sidebar_assignments (
    target_kind TEXT NOT NULL CHECK (target_kind IN ('space','page')),
    target_slug TEXT NOT NULL,
    sidebar_id BIGINT NOT NULL REFERENCES sidebars(id) ON DELETE CASCADE,
    PRIMARY KEY (target_kind,target_slug)
);
