-- Crawler / bot defense policy.
-- Default: "standard" (block AI scrapers, allow search engines).
INSERT INTO settings (key, value, updated_at) VALUES
    ('crawler.policy', 'standard', 0)
ON CONFLICT DO NOTHING;
