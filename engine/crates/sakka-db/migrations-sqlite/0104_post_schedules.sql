-- Immutable schedule request acknowledgements survive later reconfiguration.
CREATE TABLE post_schedule_requests (
 request_id TEXT PRIMARY KEY, post_id TEXT NOT NULL REFERENCES post_document_heads(post_id),
 actor_id BIGINT NOT NULL, saved_revision BIGINT NOT NULL, expected_version BIGINT,
 due_at TEXT NOT NULL, result_json TEXT NOT NULL,
 FOREIGN KEY(post_id,saved_revision) REFERENCES post_document_revisions(post_id,revision)
);
-- Rust performs the one-time RFC3339 conversion without discarding nanoseconds.
CREATE TABLE post_schedule_state (id INTEGER PRIMARY KEY CHECK(id=1), canonical_due_times BOOLEAN NOT NULL DEFAULT FALSE);
INSERT INTO post_schedule_state(id) VALUES(1);
CREATE TRIGGER post_schedule_requests_no_update BEFORE UPDATE ON post_schedule_requests BEGIN SELECT RAISE(ABORT,'Schedule requests are immutable'); END;
