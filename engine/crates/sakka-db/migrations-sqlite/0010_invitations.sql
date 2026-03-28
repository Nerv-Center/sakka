CREATE TABLE invitations (
    token_hash  TEXT    PRIMARY KEY,          -- sha256(raw_token), hex-encoded
    email       TEXT,                         -- optional; pre-fills signup form
    role        TEXT    NOT NULL DEFAULT 'author',
    invited_by  INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at  INTEGER NOT NULL,
    expires_at  INTEGER NOT NULL,
    used_at     INTEGER                       -- NULL = not yet used
);
CREATE INDEX invitations_expires ON invitations(expires_at);
