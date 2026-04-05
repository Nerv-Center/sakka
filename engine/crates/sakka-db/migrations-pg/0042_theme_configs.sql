-- Replaces theme_component_configs (flat KV) with theme_configs (scope/key/JSON).
-- Creates theme_assignments for scope→theme mapping.
-- Migrates portal data from settings to theme_configs.
-- Renames built-in theme "default" → "vanilla-base".

-- 1. Create new tables -------------------------------------------------------

CREATE TABLE IF NOT EXISTS theme_configs (
    theme_slug TEXT    NOT NULL,
    scope      TEXT    NOT NULL,
    key        TEXT    NOT NULL,
    config     TEXT    NOT NULL,
    updated_at BIGINT  NOT NULL,
    PRIMARY KEY (theme_slug, scope, key)
);

CREATE TABLE IF NOT EXISTS theme_assignments (
    scope      TEXT    PRIMARY KEY,
    theme_slug TEXT    NOT NULL,
    updated_at BIGINT  NOT NULL
);

-- 2. Migrate component configs -----------------------------------------------
-- Old key format: "component.spoiler.blur_amount"
--   → scope = "component"
--   → key   = component name (between first and second dot)
--   → config = JSON object aggregating all field→value pairs
--
-- split_part(key, '.', 2) extracts the component name.
-- split_part(key, '.', 3) extracts the field name (works for single-dot fields).
-- For keys with more than 3 dots we use substring to get everything after
-- the second dot.

INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    tcc.theme_slug,
    'component',
    split_part(tcc.key, '.', 2),
    json_object_agg(
        -- field name: everything after "component.<name>."
        substring(
            tcc.key
            FROM length('component.' || split_part(tcc.key, '.', 2) || '.') + 1
        ),
        tcc.value
    )::text,
    MAX(tcc.updated_at)
FROM theme_component_configs tcc
WHERE tcc.key LIKE 'component.%.%'
GROUP BY tcc.theme_slug, split_part(tcc.key, '.', 2)
ON CONFLICT DO NOTHING;

-- 3. Seed theme_assignments --------------------------------------------------

INSERT INTO theme_assignments (scope, theme_slug, updated_at)
VALUES (
    'default',
    COALESCE(
        NULLIF((SELECT value FROM settings WHERE key = 'site.default_theme'), ''),
        'default'
    ),
    EXTRACT(EPOCH FROM NOW())::BIGINT
)
ON CONFLICT DO NOTHING;

-- Only add a homepage override if it differs from the default theme.
INSERT INTO theme_assignments (scope, theme_slug, updated_at)
SELECT 'homepage', value, EXTRACT(EPOCH FROM NOW())::BIGINT
FROM settings
WHERE key = 'site.homepage_theme'
  AND value != ''
  AND value != COALESCE(
      (SELECT value FROM settings WHERE key = 'site.default_theme'),
      'default'
  )
ON CONFLICT DO NOTHING;

-- 4. Migrate portal data from settings → theme_configs -----------------------

INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    COALESCE(
        NULLIF((SELECT value FROM settings WHERE key = 'site.default_theme'), ''),
        'default'
    ),
    'portal', 'sections',
    COALESCE(
        (SELECT value FROM settings WHERE key = 'home.sections'),
        '[{"type":"spaces"}]'
    ),
    EXTRACT(EPOCH FROM NOW())::BIGINT
ON CONFLICT DO NOTHING;

INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    COALESCE(
        NULLIF((SELECT value FROM settings WHERE key = 'site.default_theme'), ''),
        'default'
    ),
    'portal', 'nav_links',
    COALESCE(
        (SELECT value FROM settings WHERE key = 'site.nav_links'),
        '[]'
    ),
    EXTRACT(EPOCH FROM NOW())::BIGINT
ON CONFLICT DO NOTHING;

INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    COALESCE(
        NULLIF((SELECT value FROM settings WHERE key = 'site.default_theme'), ''),
        'default'
    ),
    'portal', 'header',
    json_build_object(
        'logo_url',      COALESCE((SELECT value FROM settings WHERE key = 'header.logo_url'), ''),
        'logo_position', COALESCE((SELECT value FROM settings WHERE key = 'header.logo_position'), 'left'),
        'logo_size',     COALESCE((SELECT value FROM settings WHERE key = 'header.logo_size'), 'medium'),
        'show_title',    COALESCE((SELECT value FROM settings WHERE key = 'header.show_title'), 'true')
    )::text,
    EXTRACT(EPOCH FROM NOW())::BIGINT
ON CONFLICT DO NOTHING;

INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    COALESCE(
        NULLIF((SELECT value FROM settings WHERE key = 'site.default_theme'), ''),
        'default'
    ),
    'portal', 'footer',
    json_build_object(
        'text', COALESCE((SELECT value FROM settings WHERE key = 'site.footer_text'), '')
    )::text,
    EXTRACT(EPOCH FROM NOW())::BIGINT
ON CONFLICT DO NOTHING;

-- 5. Clean up migrated settings keys ----------------------------------------

DELETE FROM settings WHERE key IN (
    'home.sections', 'site.nav_links', 'site.footer_text',
    'header.logo_url', 'header.logo_position', 'header.logo_size',
    'header.show_title'
);

-- 6. Rename built-in theme "default" → "vanilla-base" -----------------------

UPDATE theme_configs SET theme_slug = 'vanilla-base'
WHERE theme_slug = 'default';

UPDATE theme_assignments SET theme_slug = 'vanilla-base'
WHERE theme_slug = 'default';

UPDATE settings SET value = 'vanilla-base'
WHERE key = 'site.default_theme' AND value = 'default';

UPDATE settings SET value = 'vanilla-base'
WHERE key = 'site.homepage_theme' AND value = 'default';

-- 7. Drop old table ----------------------------------------------------------

DROP TABLE IF EXISTS theme_component_configs;
