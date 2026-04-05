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
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (theme_slug, scope, key)
);

CREATE TABLE IF NOT EXISTS theme_assignments (
    scope      TEXT    PRIMARY KEY,
    theme_slug TEXT    NOT NULL,
    updated_at INTEGER NOT NULL
);

-- 2. Migrate component configs -----------------------------------------------
-- Old key format: "component.spoiler.blur_amount"
--   → scope = "component"
--   → key   = "spoiler"
--   → config = {"blur_amount": "10", ...}  (JSON object per component)
--
-- We extract the component name (text between first and second dot),
-- then aggregate all field→value pairs into a JSON object.

INSERT OR IGNORE INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    tcc.theme_slug,
    'component',
    -- component name = strip "component." prefix, take up to next "."
    substr(
        substr(tcc.key, length('component.') + 1),
        1,
        instr(substr(tcc.key, length('component.') + 1), '.') - 1
    ),
    json_group_object(
        -- field name = everything after "component.<name>."
        substr(
            tcc.key,
            length('component.') + 1
                + instr(substr(tcc.key, length('component.') + 1), '.')
        ),
        tcc.value
    ),
    MAX(tcc.updated_at)
FROM theme_component_configs tcc
WHERE tcc.key LIKE 'component.%.%'
GROUP BY tcc.theme_slug,
         substr(
             substr(tcc.key, length('component.') + 1),
             1,
             instr(substr(tcc.key, length('component.') + 1), '.') - 1
         );

-- 3. Seed theme_assignments --------------------------------------------------

INSERT OR IGNORE INTO theme_assignments (scope, theme_slug, updated_at)
SELECT 'default',
       COALESCE(
           NULLIF((SELECT value FROM settings WHERE key = 'site.default_theme'), ''),
           'default'
       ),
       CAST(strftime('%s', 'now') AS INTEGER);

-- Only add a homepage override if it differs from the default theme.
INSERT OR IGNORE INTO theme_assignments (scope, theme_slug, updated_at)
SELECT 'homepage', value, CAST(strftime('%s', 'now') AS INTEGER)
FROM settings
WHERE key = 'site.homepage_theme'
  AND value != ''
  AND value != COALESCE(
      (SELECT value FROM settings WHERE key = 'site.default_theme'),
      'default'
  );

-- 4. Migrate portal data from settings → theme_configs -----------------------
-- All portal data goes under the default theme.

INSERT OR IGNORE INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    COALESCE(
        (SELECT value FROM settings WHERE key = 'site.default_theme'),
        'default'
    ),
    'portal', 'sections',
    COALESCE(
        (SELECT value FROM settings WHERE key = 'home.sections'),
        '[{"type":"spaces"}]'
    ),
    CAST(strftime('%s', 'now') AS INTEGER);

INSERT OR IGNORE INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    COALESCE(
        (SELECT value FROM settings WHERE key = 'site.default_theme'),
        'default'
    ),
    'portal', 'nav_links',
    COALESCE(
        (SELECT value FROM settings WHERE key = 'site.nav_links'),
        '[]'
    ),
    CAST(strftime('%s', 'now') AS INTEGER);

INSERT OR IGNORE INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    COALESCE(
        (SELECT value FROM settings WHERE key = 'site.default_theme'),
        'default'
    ),
    'portal', 'header',
    json_object(
        'logo_url',      COALESCE((SELECT value FROM settings WHERE key = 'header.logo_url'), ''),
        'logo_position', COALESCE((SELECT value FROM settings WHERE key = 'header.logo_position'), 'left'),
        'logo_size',     COALESCE((SELECT value FROM settings WHERE key = 'header.logo_size'), 'medium'),
        'show_title',    COALESCE((SELECT value FROM settings WHERE key = 'header.show_title'), 'true')
    ),
    CAST(strftime('%s', 'now') AS INTEGER);

INSERT OR IGNORE INTO theme_configs (theme_slug, scope, key, config, updated_at)
SELECT
    COALESCE(
        (SELECT value FROM settings WHERE key = 'site.default_theme'),
        'default'
    ),
    'portal', 'footer',
    json_object(
        'text', COALESCE((SELECT value FROM settings WHERE key = 'site.footer_text'), '')
    ),
    CAST(strftime('%s', 'now') AS INTEGER);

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
