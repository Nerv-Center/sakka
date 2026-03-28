-- Home page sections (JSON array of section objects)
INSERT INTO settings (key, value, updated_at)
VALUES ('home.sections', '[{"type":"spaces"}]', 0)
ON CONFLICT DO NOTHING;

-- Configurable footer text (empty = default "Powered by Sakka")
INSERT INTO settings (key, value, updated_at)
VALUES ('site.footer_text', '', 0)
ON CONFLICT DO NOTHING;
