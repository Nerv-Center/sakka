-- Move visual style settings (bg effects, decoration layers) from global
-- settings to per-theme theme_configs (scope = "style").

-- Migrate page_bg_effects → theme_configs(default_theme, style, bg_effects)
INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    (SELECT theme_slug FROM theme_assignments WHERE scope = 'default'),
    'style', 'bg_effects',
    s.value,
    EXTRACT(EPOCH FROM NOW())::BIGINT
FROM settings s
WHERE s.key = 'site.page_bg_effects' AND s.value != ''
ON CONFLICT DO NOTHING;

-- Legacy single homepage effect → merge into bg_effects if no per-page config
INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    (SELECT theme_slug FROM theme_assignments WHERE scope = 'default'),
    'style', 'bg_effects',
    json_build_object('homepage', s.value::json)::text,
    EXTRACT(EPOCH FROM NOW())::BIGINT
FROM settings s
WHERE s.key = 'site.homepage_bg_effect' AND s.value != ''
  AND NOT EXISTS (SELECT 1 FROM settings WHERE key = 'site.page_bg_effects' AND value != '')
ON CONFLICT DO NOTHING;

-- Migrate decoration_layers → theme_configs(default_theme, style, decoration_layers)
INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    (SELECT theme_slug FROM theme_assignments WHERE scope = 'default'),
    'style', 'decoration_layers',
    s.value,
    EXTRACT(EPOCH FROM NOW())::BIGINT
FROM settings s
WHERE s.key = 'site.decoration_layers' AND s.value != ''
ON CONFLICT DO NOTHING;

-- Clean up migrated keys
DELETE FROM settings WHERE key IN (
    'site.page_bg_effects', 'site.homepage_bg_effect', 'site.decoration_layers'
);
