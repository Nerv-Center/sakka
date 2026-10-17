CREATE TABLE publication_operations (
    id TEXT PRIMARY KEY,
    request_id TEXT NOT NULL UNIQUE,
    resource_kind TEXT NOT NULL CHECK (resource_kind IN ('page','sidebar')),
    resource_id BIGINT NOT NULL,
    revision BIGINT NOT NULL,
    snapshot_json TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('queued','building','succeeded','failed','interrupted')),
    generation TEXT,
    details TEXT,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL
);
CREATE UNIQUE INDEX publication_active_resource ON publication_operations(resource_kind,resource_id)
    WHERE status IN ('queued','building');
CREATE INDEX publication_pending ON publication_operations(status,created_at);
CREATE TABLE publication_queue_state (id INTEGER PRIMARY KEY CHECK (id=1), last_created_at BIGINT NOT NULL);
INSERT INTO publication_queue_state (id,last_created_at) VALUES (1,0);
