CREATE TABLE space_pages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    page_key TEXT NOT NULL UNIQUE REFERENCES content_references(key),
    space_slug TEXT NOT NULL REFERENCES spaces(slug) ON UPDATE CASCADE ON DELETE CASCADE,
    draft_slug TEXT NOT NULL,
    draft_title TEXT NOT NULL,
    draft_json TEXT NOT NULL,
    revision BIGINT NOT NULL DEFAULT 1,
    published_slug TEXT,
    published_title TEXT,
    published_json TEXT,
    published_revision BIGINT,
    UNIQUE(space_slug,draft_slug)
);
CREATE INDEX space_pages_owner ON space_pages(space_slug,id);
CREATE INDEX space_pages_owner_publication ON space_pages(space_slug,published_revision,id);
CREATE TABLE space_page_routes (
    space_slug TEXT NOT NULL REFERENCES spaces(slug) ON UPDATE CASCADE ON DELETE CASCADE,
    slug TEXT NOT NULL,
    page_id BIGINT NOT NULL REFERENCES space_pages(id) ON DELETE CASCADE,
    PRIMARY KEY(space_slug,slug)
);
CREATE INDEX space_page_routes_page ON space_page_routes(page_id);
CREATE TABLE space_navigation (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    space_slug TEXT NOT NULL UNIQUE REFERENCES spaces(slug) ON UPDATE CASCADE ON DELETE CASCADE,
    draft_json TEXT NOT NULL,
    revision BIGINT NOT NULL DEFAULT 1,
    published_json TEXT,
    published_revision BIGINT
);

CREATE TABLE publication_operations_next (
    id TEXT PRIMARY KEY,
    request_id TEXT NOT NULL UNIQUE,
    resource_kind TEXT NOT NULL CHECK(resource_kind IN ('page','sidebar','space_portal','space_page','space_navigation')),
    resource_id BIGINT NOT NULL,
    revision BIGINT NOT NULL,
    snapshot_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK(status IN ('queued','building','succeeded','failed','interrupted')),
    generation TEXT,
    details TEXT,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL
);
INSERT INTO publication_operations_next SELECT * FROM publication_operations;
DROP TABLE publication_operations;
ALTER TABLE publication_operations_next RENAME TO publication_operations;
CREATE UNIQUE INDEX publication_active_resource ON publication_operations(resource_kind,resource_id)
    WHERE status IN ('queued','building');
CREATE INDEX publication_pending ON publication_operations(status,created_at);

CREATE TABLE content_dependencies (
    source_kind TEXT NOT NULL,
    source_id BIGINT NOT NULL,
    source_owner TEXT NOT NULL,
    phase TEXT NOT NULL CHECK(phase IN ('pending','published')),
    target_key TEXT NOT NULL REFERENCES content_references(key),
    owner_key TEXT NOT NULL REFERENCES content_references(key),
    section_id TEXT NOT NULL DEFAULT '',
    PRIMARY KEY(source_kind,source_id,phase,target_key,owner_key,section_id)
);
CREATE INDEX content_dependencies_target ON content_dependencies(target_key,phase);
CREATE INDEX content_dependencies_owner ON content_dependencies(owner_key,phase);

CREATE TABLE space_export_generations (
    generation TEXT PRIMARY KEY,
    snapshot_json TEXT NOT NULL
);
