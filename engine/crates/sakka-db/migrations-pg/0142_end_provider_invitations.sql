-- Registration cannot check a provider identity, so an invitation bound to one
-- is no longer accepted. End those still open, so lists show them as expired.
UPDATE invitations SET expires_at = FLOOR(EXTRACT(EPOCH FROM now()))::BIGINT
WHERE identity_type IN ('oauth', 'euid') AND expires_at > FLOOR(EXTRACT(EPOCH FROM now()))::BIGINT;
