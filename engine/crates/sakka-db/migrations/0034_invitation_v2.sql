-- Invitation system v2: identity-based invitations, scoped access,
-- multi-use tokens, theme selection, personal messages.

ALTER TABLE invitations ADD COLUMN identity_type  TEXT;
ALTER TABLE invitations ADD COLUMN identity_value TEXT;
ALTER TABLE invitations ADD COLUMN scope_type     TEXT NOT NULL DEFAULT 'site';
ALTER TABLE invitations ADD COLUMN scope_value    TEXT;
ALTER TABLE invitations ADD COLUMN max_uses       INTEGER NOT NULL DEFAULT 1;
ALTER TABLE invitations ADD COLUMN use_count      INTEGER NOT NULL DEFAULT 0;
ALTER TABLE invitations ADD COLUMN theme          TEXT;
ALTER TABLE invitations ADD COLUMN message        TEXT;

CREATE INDEX invitations_identity ON invitations(identity_type, identity_value)
  WHERE identity_type IS NOT NULL;
