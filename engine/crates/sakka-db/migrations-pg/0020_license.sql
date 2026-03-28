-- Add license column to posts (per-post override, NULL = use site default)
ALTER TABLE posts ADD COLUMN license TEXT;

-- Seed the site-wide default license setting
INSERT INTO settings (key, value, updated_at) VALUES ('site.default_license', '', 0)
ON CONFLICT DO NOTHING;
