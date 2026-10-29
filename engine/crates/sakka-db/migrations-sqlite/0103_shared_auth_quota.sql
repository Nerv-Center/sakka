CREATE TABLE auth_quota (
    ip     TEXT PRIMARY KEY,
    tat_ms INTEGER NOT NULL CHECK (tat_ms >= 0)
);
CREATE INDEX idx_auth_quota_tat_ms ON auth_quota(tat_ms, ip);
