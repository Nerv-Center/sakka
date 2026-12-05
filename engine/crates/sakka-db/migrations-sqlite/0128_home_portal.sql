-- The instance home Portal: one draft row with a published snapshot.
CREATE TABLE home_portal (
 id INTEGER PRIMARY KEY CHECK(id=1),
 draft_json TEXT NOT NULL,
 revision BIGINT NOT NULL DEFAULT 1,
 published_json TEXT,
 published_revision BIGINT
);
CREATE TRIGGER public_home_portal_insert AFTER INSERT ON home_portal WHEN NEW.published_json IS NOT NULL BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_home_portal_update AFTER UPDATE OF published_json ON home_portal WHEN OLD.published_json IS NOT NEW.published_json BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_home_portal_delete AFTER DELETE ON home_portal WHEN OLD.published_json IS NOT NULL BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
-- Dropping publication_operations cascades into post_publication_claims, so
-- the claims are kept aside during the rebuild and restored after it.
CREATE TEMP TABLE post_publication_claims_kept AS
 SELECT operation_id,post_id,requested_by,space,category,slug,note FROM post_publication_claims;
CREATE TABLE publication_operations_next (
 id TEXT PRIMARY KEY, request_id TEXT NOT NULL UNIQUE,
 resource_kind TEXT NOT NULL CHECK(resource_kind IN ('page','sidebar','space_portal','space_page','space_navigation','post','home_portal')),
 resource_id BIGINT NOT NULL, revision BIGINT NOT NULL, snapshot_json TEXT NOT NULL,
 status TEXT NOT NULL CHECK(status IN ('queued','building','succeeded','failed','interrupted')),
 generation TEXT, details TEXT, created_at BIGINT NOT NULL, updated_at BIGINT NOT NULL
);
INSERT INTO publication_operations_next (id,request_id,resource_kind,resource_id,revision,snapshot_json,status,generation,details,created_at,updated_at)
 SELECT id,request_id,resource_kind,resource_id,revision,snapshot_json,status,generation,details,created_at,updated_at FROM publication_operations;
DROP TABLE publication_operations;
ALTER TABLE publication_operations_next RENAME TO publication_operations;
CREATE UNIQUE INDEX publication_active_resource ON publication_operations(resource_kind,resource_id) WHERE status IN ('queued','building');
CREATE INDEX publication_pending ON publication_operations(status,created_at);
CREATE TRIGGER post_publication_capture_no_update
BEFORE UPDATE OF id,request_id,resource_kind,resource_id,revision,snapshot_json ON publication_operations
WHEN OLD.resource_kind='post'
BEGIN SELECT RAISE(ABORT,'Post publication inputs are immutable'); END;
INSERT INTO post_publication_claims (operation_id,post_id,requested_by,space,category,slug,note)
 SELECT operation_id,post_id,requested_by,space,category,slug,note FROM post_publication_claims_kept;
DROP TABLE post_publication_claims_kept;
