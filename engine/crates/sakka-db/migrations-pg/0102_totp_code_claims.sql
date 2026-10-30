CREATE TABLE totp_code_claims (
    user_id   BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    code_hash TEXT   NOT NULL,
    used_at   BIGINT NOT NULL,
    PRIMARY KEY (user_id, code_hash)
);
CREATE INDEX idx_totp_code_claims_used_at ON totp_code_claims(used_at);
