CREATE TABLE space_portals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    space_slug TEXT NOT NULL UNIQUE REFERENCES spaces(slug) ON DELETE CASCADE ON UPDATE CASCADE,
    draft_json TEXT NOT NULL,
    revision BIGINT NOT NULL DEFAULT 1,
    published_json TEXT,
    published_revision BIGINT
);

-- SQLite cannot alter a CHECK constraint. Preserve accepted requests and their
-- immutable snapshots while extending the existing target vocabulary.
CREATE TABLE publication_operations_next (
    id TEXT PRIMARY KEY,
    request_id TEXT NOT NULL UNIQUE,
    resource_kind TEXT NOT NULL CHECK (resource_kind IN ('page','sidebar','space_portal')),
    resource_id BIGINT NOT NULL,
    revision BIGINT NOT NULL,
    snapshot_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('queued','building','succeeded','failed','interrupted')),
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
