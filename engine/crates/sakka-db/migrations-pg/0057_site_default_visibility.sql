-- Seed the instance-level default post visibility setting.
-- Empty string = "public" (the hardcoded fallback before this setting existed).
INSERT INTO settings (key, value, updated_at) VALUES ('site.default_visibility', '', 0)
ON CONFLICT (key) DO NOTHING;
