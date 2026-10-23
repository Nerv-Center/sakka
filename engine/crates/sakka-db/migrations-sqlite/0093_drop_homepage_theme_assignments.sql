-- The homepage takes its theme from the site.homepage_theme setting only.
-- Older admin versions could also store it as the 'homepage' row of
-- theme_assignments ("Assign to homepage"). The homepage page itself rendered
-- with the setting, but its background, decorations and addons followed the
-- row, so the row records the owner's choice too.
--
-- Keep the setting when it names a theme. Otherwise move the row's theme into
-- it, unless the setting was cleared after the row was written: then the
-- owner cleared the homepage theme on purpose (this also covers rows that
-- migration 0042 copied from the setting). Then remove the row.
INSERT INTO settings (key, value, updated_at)
SELECT 'site.homepage_theme', a.theme_slug, CAST(strftime('%s', 'now') AS INTEGER)
FROM theme_assignments a
WHERE a.scope = 'homepage'
  AND NOT EXISTS (
      SELECT 1 FROM settings s
      WHERE s.key = 'site.homepage_theme'
        AND (s.value <> '' OR s.updated_at > a.updated_at)
  )
ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at;

DELETE FROM theme_assignments WHERE scope = 'homepage';
