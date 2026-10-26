CREATE TABLE media_cap_revocations (
    token_hash TEXT PRIMARY KEY,
    expires_at INTEGER NOT NULL
);

CREATE INDEX idx_media_cap_revocations_expiry ON media_cap_revocations(expires_at);
