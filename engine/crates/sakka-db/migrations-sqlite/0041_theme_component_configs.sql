-- Theme-scoped component configuration.
--
-- Replaces the global `component.*` keys in the settings table with
-- per-theme overrides.  Code-defined defaults are NOT stored here;
-- a missing row means "use the code default".

CREATE TABLE IF NOT EXISTS theme_component_configs (
    theme_slug TEXT    NOT NULL,
    key        TEXT    NOT NULL,
    value      TEXT    NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (theme_slug, key)
);

-- Migrate existing global component configs to the active theme.
-- Uses COALESCE to fall back to 'default' if no theme is set yet.
INSERT OR IGNORE INTO theme_component_configs (theme_slug, key, value, updated_at)
SELECT
    COALESCE(
        (SELECT value FROM settings WHERE key = 'site.default_theme'),
        'default'
    ),
    s.key,
    s.value,
    s.updated_at
FROM settings s
WHERE s.key LIKE 'component.%';

-- Clean up migrated rows from the settings table.
DELETE FROM settings WHERE key LIKE 'component.%';
