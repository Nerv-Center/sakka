-- Registration cannot check a provider identity, so an invitation bound to one
-- is no longer accepted. End those still open, so lists show them as expired.
UPDATE invitations SET expires_at = CAST(strftime('%s','now') AS INTEGER)
WHERE identity_type IN ('oauth', 'euid') AND expires_at > CAST(strftime('%s','now') AS INTEGER);
