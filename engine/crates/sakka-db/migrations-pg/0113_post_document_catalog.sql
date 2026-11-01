-- Private, replaceable metadata projection; immutable raw revisions remain authoritative.
CREATE TABLE post_document_catalog (
 post_id TEXT PRIMARY KEY REFERENCES post_document_heads(post_id) ON DELETE CASCADE,
 revision BIGINT NOT NULL, source_hash TEXT NOT NULL,
 metadata_json TEXT NOT NULL, metadata_hash TEXT NOT NULL, content_type TEXT NOT NULL,
 saved_at BIGINT NOT NULL, authored_date TEXT NOT NULL,
 date_sort_seconds BIGINT NOT NULL, date_sort_nanos INTEGER NOT NULL,
 FOREIGN KEY(post_id,revision,source_hash) REFERENCES post_document_revisions(post_id,revision,source_hash) ON DELETE CASCADE
);
