CREATE TABLE user_totp (
    user_id    INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    secret     TEXT    NOT NULL,  -- base32-encoded TOTP secret (RFC 6238 / SHA-1)
    created_at INTEGER NOT NULL
);
