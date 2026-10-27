-- Exact private-save retries retain acknowledgement metadata, never a second source body.
CREATE TABLE post_document_save_receipts (
 post_id TEXT NOT NULL, actor_id BIGINT NOT NULL, request_id TEXT NOT NULL,
 request_hash TEXT NOT NULL, revision BIGINT NOT NULL CHECK(revision>0), published_revision BIGINT,
 schedule_json TEXT, created_at BIGINT NOT NULL,
 PRIMARY KEY(post_id,actor_id,request_id),
 FOREIGN KEY(post_id,revision) REFERENCES post_document_revisions(post_id,revision) ON DELETE CASCADE
);
