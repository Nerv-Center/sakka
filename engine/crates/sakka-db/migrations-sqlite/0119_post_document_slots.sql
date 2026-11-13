-- Retain bounded draft slots and published versions with durable revision identities.
ALTER TABLE post_document_heads ADD COLUMN revision_counter BIGINT NOT NULL DEFAULT 0;
ALTER TABLE post_document_heads ADD COLUMN live_version BIGINT;
ALTER TABLE post_document_heads ADD COLUMN base_version BIGINT;
ALTER TABLE post_document_heads ADD COLUMN address_follows_title BOOLEAN NOT NULL DEFAULT FALSE;
ALTER TABLE post_document_heads ADD COLUMN draft_publish_hash TEXT;
ALTER TABLE post_document_heads ADD COLUMN file_removed BOOLEAN NOT NULL DEFAULT FALSE;
UPDATE post_document_heads SET revision_counter=(
 SELECT COALESCE(MAX(revision),0) FROM post_document_revisions r
 WHERE r.post_id=post_document_heads.post_id
);

CREATE TABLE post_document_draft_slots (
 post_id TEXT NOT NULL, slot BIGINT NOT NULL CHECK(slot > 0), revision BIGINT NOT NULL,
 edit_session TEXT, kept BOOLEAN NOT NULL DEFAULT FALSE,
 saved_at BIGINT NOT NULL, saved_by BIGINT,
 PRIMARY KEY(post_id,slot),
 FOREIGN KEY(post_id,revision) REFERENCES post_document_revisions(post_id,revision)
);
CREATE INDEX post_document_draft_slot_revision ON post_document_draft_slots(post_id,revision);
CREATE INDEX post_document_creation_receipt_revision ON post_document_creation_receipts(post_id,revision);
CREATE INDEX post_schedule_request_revision ON post_schedule_requests(post_id,saved_revision);

CREATE TABLE post_document_versions (
 post_id TEXT NOT NULL REFERENCES post_document_heads(post_id),
 version BIGINT NOT NULL CHECK(version > 0), revision BIGINT NOT NULL,
 raw_post TEXT NOT NULL, source_hash TEXT NOT NULL, publish_hash TEXT NOT NULL,
 origin TEXT NOT NULL CHECK(origin IN ('editor','file','unpublish','legacy')),
 draft BOOLEAN NOT NULL, note TEXT CHECK(note IS NULL OR length(note) <= 500),
 published_at BIGINT NOT NULL, published_by BIGINT,
 PRIMARY KEY(post_id,version),
 FOREIGN KEY(post_id,revision) REFERENCES post_document_revisions(post_id,revision)
);
ALTER TABLE post_publication_claims ADD COLUMN note TEXT CHECK(note IS NULL OR length(note) <= 500);

CREATE TABLE post_published_sources_next (
 post_id TEXT PRIMARY KEY REFERENCES post_document_heads(post_id), revision BIGINT NOT NULL,
 input_json TEXT NOT NULL, operation_id TEXT, generation TEXT,
 space TEXT NOT NULL, category TEXT NOT NULL, slug TEXT NOT NULL,
 FOREIGN KEY(post_id,revision) REFERENCES post_document_revisions(post_id,revision)
);
INSERT INTO post_published_sources_next SELECT * FROM post_published_sources;
DROP TABLE post_published_sources;
ALTER TABLE post_published_sources_next RENAME TO post_published_sources;
CREATE TRIGGER public_post_sources_insert AFTER INSERT ON post_published_sources
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_post_sources_update AFTER UPDATE ON post_published_sources
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
CREATE TRIGGER public_post_sources_delete AFTER DELETE ON post_published_sources
BEGIN UPDATE public_build_state SET revision=revision+1 WHERE id=1; END;
