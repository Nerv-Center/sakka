CREATE TABLE sessions (
    token      TEXT   PRIMARY KEY,
    created_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL
);

CREATE INDEX sessions_expires ON sessions(expires_at);
