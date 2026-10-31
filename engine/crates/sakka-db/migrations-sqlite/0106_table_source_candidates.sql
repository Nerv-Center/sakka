-- Transient source staging does not create an article.
CREATE UNIQUE INDEX post_document_space_identity ON post_document_heads(post_id,space);
CREATE TABLE authoring_sessions (
 owner_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 space_slug TEXT NOT NULL REFERENCES spaces(slug), draft_session_id TEXT NOT NULL UNIQUE,
 adopted_post_id TEXT, expires_at BIGINT NOT NULL,
 PRIMARY KEY(owner_id,space_slug,draft_session_id),
 FOREIGN KEY(adopted_post_id,space_slug) REFERENCES post_document_heads(post_id,space)
);
CREATE TABLE table_source_candidates (
 id TEXT PRIMARY KEY, owner_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
 space_slug TEXT NOT NULL, post_id TEXT, draft_session_id TEXT,
 binding_id TEXT NOT NULL, connection_id TEXT NOT NULL, connection_revision BIGINT NOT NULL,
 starting_id TEXT, starting_hash TEXT, csv_utf8 TEXT NOT NULL, sha256 TEXT NOT NULL,
 fetched_at TEXT NOT NULL, expires_at BIGINT NOT NULL,
 CHECK((post_id IS NULL) <> (draft_session_id IS NULL)),
 CHECK((starting_id IS NULL) = (starting_hash IS NULL)),
 FOREIGN KEY(post_id,space_slug) REFERENCES post_document_heads(post_id,space),
 FOREIGN KEY(owner_id,space_slug,draft_session_id) REFERENCES authoring_sessions(owner_id,space_slug,draft_session_id),
 FOREIGN KEY(connection_id,space_slug) REFERENCES table_source_connections(id,space_slug) ON DELETE CASCADE,
 FOREIGN KEY(connection_id,connection_revision) REFERENCES table_source_connection_revisions(connection_id,revision) ON DELETE CASCADE
);
CREATE INDEX table_source_candidate_quota ON table_source_candidates(owner_id,expires_at);
CREATE INDEX table_source_candidate_target ON table_source_candidates(owner_id,space_slug,post_id,draft_session_id,binding_id);
