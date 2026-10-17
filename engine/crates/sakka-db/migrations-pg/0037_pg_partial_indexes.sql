-- PostgreSQL-specific partial indexes for hot queries.
-- These complement the standard indexes (which exist on both databases).

-- Session tokens already have a primary-key index. Expiry remains a query
-- condition: NOW() is not immutable and cannot appear in an index predicate.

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
