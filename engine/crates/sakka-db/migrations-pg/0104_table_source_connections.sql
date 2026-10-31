-- Space-scoped connections point only at one immutable captured configuration.
CREATE TABLE table_source_connections (
    id TEXT PRIMARY KEY,
    space_slug TEXT NOT NULL REFERENCES spaces(slug) ON DELETE CASCADE ON UPDATE CASCADE,
    label TEXT NOT NULL,
    current_revision BIGINT NOT NULL CHECK (current_revision > 0),
    disabled BOOLEAN NOT NULL DEFAULT FALSE,
    created_by BIGINT REFERENCES users(id) ON DELETE SET NULL,
    UNIQUE(id, space_slug)
);
CREATE TABLE table_source_connection_revisions (
    connection_id TEXT NOT NULL REFERENCES table_source_connections(id) ON DELETE CASCADE,
    revision BIGINT NOT NULL CHECK (revision > 0),
    endpoint TEXT NOT NULL,
    mapping_json TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    PRIMARY KEY(connection_id, revision)
);
ALTER TABLE table_source_connections ADD CONSTRAINT table_source_current_revision
    FOREIGN KEY(id, current_revision)
    REFERENCES table_source_connection_revisions(connection_id, revision)
    DEFERRABLE INITIALLY DEFERRED;
CREATE INDEX table_source_connections_space_label
    ON table_source_connections(space_slug, label, id);
CREATE FUNCTION reject_table_source_revision_update() RETURNS trigger AS $$
BEGIN RAISE EXCEPTION 'Table source revisions are immutable'; END;
$$ LANGUAGE plpgsql;
CREATE TRIGGER table_source_revisions_no_update
BEFORE UPDATE ON table_source_connection_revisions
FOR EACH ROW EXECUTE FUNCTION reject_table_source_revision_update();
