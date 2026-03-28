-- PostgreSQL-specific partial indexes for hot queries.
-- These complement the standard indexes (which exist on both databases).

-- Active sessions only — skip expired rows. Token lookups in find_for_user
-- always filter on expires_at > NOW(), so this index covers 100% of queries
-- while being much smaller than a full index.
CREATE INDEX IF NOT EXISTS sessions_active
    ON sessions (token) WHERE expires_at > EXTRACT(EPOCH FROM NOW())::BIGINT;

-- Published (non-draft) posts — the reader API always filters draft = 0.
CREATE INDEX IF NOT EXISTS posts_published
    ON posts (space, category, date DESC) WHERE draft = 0;

-- Admin users — tiny index for fast admin-check queries.
CREATE INDEX IF NOT EXISTS users_admins
    ON users (id) WHERE role = 'admin';

-- Active invitations — not expired, not fully used.
-- Admin list queries always filter on this condition.
CREATE INDEX IF NOT EXISTS invitations_active
    ON invitations (expires_at) WHERE use_count < max_uses;
