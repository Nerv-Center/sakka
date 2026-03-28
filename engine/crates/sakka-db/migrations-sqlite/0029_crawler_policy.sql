-- Crawler / bot defense policy.
-- Default: "standard" (block AI scrapers, allow search engines).
INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES
    ('crawler.policy', 'standard', 0);
