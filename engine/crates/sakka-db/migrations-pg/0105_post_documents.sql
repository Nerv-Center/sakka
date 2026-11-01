-- Private immutable authoring storage. No identity depends on the disposable posts index.
CREATE TABLE post_document_heads (
 post_id TEXT PRIMARY KEY,
 space TEXT NOT NULL REFERENCES spaces(slug), category TEXT NOT NULL, slug TEXT NOT NULL,
 owner_id BIGINT, draft_revision BIGINT NOT NULL CHECK(draft_revision > 0),
 published_revision BIGINT, legacy_baseline_revision BIGINT, legacy_baseline_hash TEXT,
 deleted_at BIGINT, created_at BIGINT NOT NULL,
 CHECK((legacy_baseline_revision IS NULL) = (legacy_baseline_hash IS NULL))

);
CREATE UNIQUE INDEX post_document_active_location ON post_document_heads(space,category,slug) WHERE deleted_at IS NULL;
CREATE TABLE post_document_revisions (
 post_id TEXT NOT NULL REFERENCES post_document_heads(post_id), revision BIGINT NOT NULL CHECK(revision > 0),
 space TEXT NOT NULL, category TEXT NOT NULL, slug TEXT NOT NULL,
 raw_post TEXT NOT NULL, source_hash TEXT NOT NULL, created_by BIGINT NOT NULL, created_at BIGINT NOT NULL,
 PRIMARY KEY(post_id,revision), UNIQUE(post_id,revision,source_hash)
);
-- Proof metadata indexes captured bytes in raw_post; it never duplicates CSV.
CREATE TABLE post_document_binding_proofs (
 post_id TEXT NOT NULL, revision BIGINT NOT NULL, binding_id TEXT NOT NULL,
 connection_id TEXT NOT NULL, connection_revision TEXT NOT NULL,
 snapshot_id TEXT NOT NULL, snapshot_hash TEXT NOT NULL, fetched_at TEXT NOT NULL,
 PRIMARY KEY(post_id,revision,binding_id),
 FOREIGN KEY(post_id,revision) REFERENCES post_document_revisions(post_id,revision)
);
CREATE INDEX post_document_binding_history ON post_document_binding_proofs(post_id,binding_id,connection_id,connection_revision,snapshot_id,snapshot_hash,fetched_at);
CREATE TABLE post_document_creation_receipts (
 actor_id BIGINT NOT NULL, space TEXT NOT NULL, request_id TEXT NOT NULL, request_hash TEXT NOT NULL,
 post_id TEXT NOT NULL, revision BIGINT NOT NULL,
 PRIMARY KEY(actor_id,space,request_id),
 FOREIGN KEY(post_id,revision) REFERENCES post_document_revisions(post_id,revision)
);
-- Schedule admission is intentionally separate from saving a draft.
CREATE TABLE post_document_schedules (
 post_id TEXT PRIMARY KEY, version BIGINT NOT NULL CHECK(version > 0), saved_revision BIGINT NOT NULL,
 due_at TEXT NOT NULL, requested_by BIGINT NOT NULL, requested_at BIGINT NOT NULL, request_id TEXT NOT NULL,
 state TEXT NOT NULL CHECK(state IN ('waiting','blocked','cancelled','admitted')),
 operation_id TEXT,
 CHECK((state='admitted') = (operation_id IS NOT NULL)),
 FOREIGN KEY(post_id,saved_revision) REFERENCES post_document_revisions(post_id,revision)
);
CREATE INDEX post_document_schedules_due ON post_document_schedules(state,due_at);
ALTER TABLE post_document_heads ADD CONSTRAINT post_document_head_revision_0 FOREIGN KEY(post_id,draft_revision) REFERENCES post_document_revisions(post_id,revision) DEFERRABLE INITIALLY DEFERRED;
ALTER TABLE post_document_heads ADD CONSTRAINT post_document_head_revision_1 FOREIGN KEY(post_id,published_revision) REFERENCES post_document_revisions(post_id,revision) DEFERRABLE INITIALLY DEFERRED;
ALTER TABLE post_document_heads ADD CONSTRAINT post_document_head_revision_2 FOREIGN KEY(post_id,legacy_baseline_revision,legacy_baseline_hash) REFERENCES post_document_revisions(post_id,revision,source_hash) DEFERRABLE INITIALLY DEFERRED;
CREATE FUNCTION reject_post_document_update() RETURNS trigger AS $$ BEGIN RAISE EXCEPTION 'Document revisions are immutable'; END; $$ LANGUAGE plpgsql;
CREATE TRIGGER post_document_revisions_no_update BEFORE UPDATE ON post_document_revisions FOR EACH ROW EXECUTE FUNCTION reject_post_document_update();
CREATE TRIGGER post_document_binding_proofs_no_update BEFORE UPDATE ON post_document_binding_proofs FOR EACH ROW EXECUTE FUNCTION reject_post_document_update();
CREATE TRIGGER post_document_creation_receipts_no_update BEFORE UPDATE ON post_document_creation_receipts FOR EACH ROW EXECUTE FUNCTION reject_post_document_update();
