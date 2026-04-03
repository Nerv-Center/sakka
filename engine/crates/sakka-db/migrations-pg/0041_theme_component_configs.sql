-- Theme-scoped component configuration.

CREATE TABLE IF NOT EXISTS theme_component_configs (
    theme_slug TEXT    NOT NULL,
    key        TEXT    NOT NULL,
    value      TEXT    NOT NULL,
    updated_at BIGINT  NOT NULL,
    PRIMARY KEY (theme_slug, key)
);

-- Migrate existing global component configs to the active theme.
INSERT INTO theme_component_configs (theme_slug, key, value, updated_at)
SELECT
    COALESCE(
        (SELECT value FROM settings WHERE key = 'site.default_theme'),
        'default'
    ),
    s.key,
    s.value,
    s.updated_at
FROM settings s
WHERE s.key LIKE 'component.%'
ON CONFLICT DO NOTHING;

DELETE FROM settings WHERE key LIKE 'component.%';
