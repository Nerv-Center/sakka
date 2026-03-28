-- Mutable site settings and component config now live in the settings KV table.
-- Values are placeholder empty strings; seed_site_settings() in serve.rs will
-- populate them from sakka.toml on first startup (updated_at = 0 is the sentinel).
INSERT INTO settings (key, value, updated_at) VALUES
    ('site.title',          '', 0),
    ('site.description',    '', 0),
    ('site.default_theme',  '', 0),
    ('site.locale',         '', 0),
    ('site.date_format',    '', 0),
    ('site.posts_per_page', '', 0),
    ('component.spoiler.blur_amount',    '10',      0),
    ('component.spoiler.placeholder_bg', '#111111', 0),
    ('component.spoiler.placeholder_fg', '#ffffff', 0)
ON CONFLICT DO NOTHING;
