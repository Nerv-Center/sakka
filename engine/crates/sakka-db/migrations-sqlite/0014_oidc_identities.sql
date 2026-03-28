-- OIDC identity links: connect external provider subjects to local user accounts.
CREATE TABLE IF NOT EXISTS oidc_identities (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    provider   TEXT    NOT NULL,   -- matches OidcProviderConfig.name in sakka.toml
    subject    TEXT    NOT NULL,   -- "sub" claim returned by the provider
    created_at INTEGER NOT NULL,
    UNIQUE(provider, subject)
);

CREATE INDEX IF NOT EXISTS oidc_identities_user ON oidc_identities(user_id);
