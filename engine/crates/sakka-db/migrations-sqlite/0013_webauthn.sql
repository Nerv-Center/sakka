-- WebAuthn passkey credentials
--
-- Each row is one registered passkey for a user.  The full credential is
-- stored as a JSON blob (webauthn-rs Passkey serialisation) so the library
-- handles any internal format changes transparently.

CREATE TABLE IF NOT EXISTS passkeys (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id         INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    credential_json TEXT    NOT NULL,
    name            TEXT    NOT NULL DEFAULT 'Passkey',
    created_at      INTEGER NOT NULL,
    last_used_at    INTEGER
);

CREATE INDEX IF NOT EXISTS passkeys_user_id ON passkeys(user_id);
