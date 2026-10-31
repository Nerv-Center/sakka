ALTER TABLE publication_operations DROP CONSTRAINT publication_operations_resource_kind_check;
ALTER TABLE publication_operations ADD CONSTRAINT publication_operations_resource_kind_check
 CHECK(resource_kind IN ('page','sidebar','space_portal','space_page','space_navigation','post'));
CREATE TABLE post_publication_resources (id BIGSERIAL PRIMARY KEY, post_id TEXT NOT NULL UNIQUE REFERENCES post_document_heads(post_id));
CREATE TABLE post_publication_claims (
 operation_id TEXT PRIMARY KEY REFERENCES publication_operations(id) ON DELETE CASCADE,
 post_id TEXT NOT NULL REFERENCES post_document_heads(post_id), requested_by BIGINT NOT NULL,
 space TEXT NOT NULL, category TEXT NOT NULL, slug TEXT NOT NULL
);
CREATE INDEX post_publication_claim_resource ON post_publication_claims(post_id);
CREATE TABLE post_published_sources (
 post_id TEXT PRIMARY KEY REFERENCES post_document_heads(post_id), revision BIGINT NOT NULL,
 input_json TEXT NOT NULL, operation_id TEXT NOT NULL, generation TEXT NOT NULL,
 space TEXT NOT NULL, category TEXT NOT NULL, slug TEXT NOT NULL,
 FOREIGN KEY(post_id,revision) REFERENCES post_document_revisions(post_id,revision)
);
CREATE TABLE post_route_reservations (
 space TEXT NOT NULL, category TEXT NOT NULL, slug TEXT NOT NULL,
 post_id TEXT NOT NULL REFERENCES post_document_heads(post_id), PRIMARY KEY(space,category,slug)
);
CREATE INDEX post_route_reservation_owner ON post_route_reservations(post_id);
INSERT INTO post_route_reservations(space,category,slug,post_id)
 SELECT r.space,r.category,r.slug,h.post_id FROM post_document_heads h
 JOIN post_document_revisions r ON r.post_id=h.post_id AND r.revision=h.legacy_baseline_revision;
CREATE TABLE post_public_retirements (
 post_id TEXT PRIMARY KEY REFERENCES post_document_heads(post_id), retired_at BIGINT NOT NULL
);
CREATE TABLE post_export_generations (
 generation TEXT PRIMARY KEY, receipt_json TEXT NOT NULL, finalized BOOLEAN NOT NULL DEFAULT FALSE
);
CREATE TABLE post_export_state (
 id INTEGER PRIMARY KEY CHECK(id=1), active_generation TEXT REFERENCES post_export_generations(generation)
);
INSERT INTO post_export_state(id) VALUES(1);
CREATE TABLE post_export_routes (
 generation TEXT NOT NULL REFERENCES post_export_generations(generation) ON DELETE CASCADE,
 post_id TEXT NOT NULL REFERENCES post_document_heads(post_id),
 space TEXT NOT NULL, category TEXT NOT NULL, slug TEXT NOT NULL, PRIMARY KEY(generation,post_id)
);
CREATE FUNCTION reject_post_publication_capture_update() RETURNS trigger AS $$
BEGIN
 IF OLD.resource_kind='post' AND
 (OLD.id,OLD.request_id,OLD.resource_kind,OLD.resource_id,OLD.revision,OLD.snapshot_json)
 IS DISTINCT FROM (NEW.id,NEW.request_id,NEW.resource_kind,NEW.resource_id,NEW.revision,NEW.snapshot_json)
 THEN RAISE EXCEPTION 'Post publication inputs are immutable'; END IF;
 RETURN NEW;
END;
$$ LANGUAGE plpgsql;
CREATE TRIGGER post_publication_capture_no_update BEFORE UPDATE ON publication_operations
 FOR EACH ROW EXECUTE FUNCTION reject_post_publication_capture_update();
