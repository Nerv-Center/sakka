-- Token scope: 'user' (full owner privilege, the existing behavior) or
-- 'convert' (machine token usable ONLY on /api/v1/convert routes). Existing
-- rows default to 'user' to preserve current behavior.
ALTER TABLE api_tokens ADD COLUMN scope TEXT NOT NULL DEFAULT 'user';
