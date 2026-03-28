-- Home page sections (JSON array of section objects)
INSERT OR IGNORE INTO settings (key, value, updated_at)
VALUES ('home.sections', '[{"type":"spaces"}]', 0);

-- Configurable footer text (empty = default "Powered by Sakka")
INSERT OR IGNORE INTO settings (key, value, updated_at)
VALUES ('site.footer_text', '', 0);
