-- Per-space media backend selection (CDN support).
-- NULL means "use the site default backend".
ALTER TABLE spaces ADD COLUMN backend_name TEXT;
