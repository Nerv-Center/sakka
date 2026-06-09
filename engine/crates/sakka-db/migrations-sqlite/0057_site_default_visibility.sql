-- Seed the instance-level default post visibility setting.
-- Empty string = "public" (the hardcoded fallback before this setting existed).
INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES ('site.default_visibility', '', 0);
