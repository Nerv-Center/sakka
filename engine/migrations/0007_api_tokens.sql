CREATE TABLE api_tokens (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id      INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    name         TEXT    NOT NULL,
    token_hash   TEXT    NOT NULL UNIQUE,   -- sha256(raw_token), hex-encoded
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER,
    expires_at   INTEGER                    -- NULL = never expires
);
CREATE INDEX api_tokens_user ON api_tokens(user_id);
CREATE INDEX api_tokens_hash ON api_tokens(token_hash);
