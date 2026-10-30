-- External source observations remain private and never advance the authoring head.
CREATE TABLE post_document_external_proposals (
 post_id TEXT NOT NULL REFERENCES post_document_heads(post_id), source_hash TEXT NOT NULL,
 raw_post TEXT NOT NULL, space TEXT NOT NULL, category TEXT NOT NULL, slug TEXT NOT NULL,
 observed_at BIGINT NOT NULL,
 PRIMARY KEY(post_id,source_hash)
);
CREATE TABLE post_document_external_aliases (
 space TEXT NOT NULL, category TEXT NOT NULL, slug TEXT NOT NULL,
 post_id TEXT NOT NULL, source_hash TEXT NOT NULL,
 PRIMARY KEY(space,category,slug),
 FOREIGN KEY(post_id,source_hash) REFERENCES post_document_external_proposals(post_id,source_hash)
);
-- Public address reads also include tombstones and historical captured locations.
CREATE INDEX post_document_retained_location ON post_document_heads(space,category,slug);
CREATE INDEX post_document_revision_location ON post_document_revisions(space,category,slug,post_id,revision);
