-- The site default theme is the site.default_theme setting only. Older admin
-- versions also kept it as the 'default' row of theme_assignments ("Make
-- default"). Keep the setting when it is set; otherwise move the row's theme
-- into it. Then remove the row.
--
-- A row naming the built-in vanilla-base is not moved: migration 0042 seeded
-- that row on every install, so it records no choice, and writing it into the
-- setting would override a default_theme set in sakka.toml.
INSERT INTO settings (key, value, updated_at)
SELECT 'site.default_theme', theme_slug, CAST(strftime('%s', 'now') AS INTEGER)
FROM theme_assignments
WHERE scope = 'default'
  AND theme_slug <> 'vanilla-base'
  AND NOT EXISTS (
      SELECT 1 FROM settings WHERE key = 'site.default_theme' AND value <> ''
  )
ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at;

DELETE FROM theme_assignments WHERE scope = 'default';
