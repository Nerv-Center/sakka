-- Performance: index invitations.expires_at for cleanup scans
CREATE INDEX IF NOT EXISTS invitations_expires ON invitations(expires_at);
