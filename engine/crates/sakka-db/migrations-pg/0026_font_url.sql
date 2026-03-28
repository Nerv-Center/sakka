INSERT INTO settings (key, value, updated_at)
VALUES ('site.font_url', '', 0)
ON CONFLICT DO NOTHING;
