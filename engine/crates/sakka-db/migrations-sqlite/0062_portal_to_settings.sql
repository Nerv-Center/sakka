-- Portal data follows the SCOPE, not the theme: home sections and nav links
-- move to instance settings, restoring the pre-0042 keys. The copied values
-- are the ones that actually render today — the homepage theme's rows
-- (homepage assignment, else the default assignment, else vanilla-base).
--
-- portal.header / portal.footer are deliberately NOT copied: the build never
-- read them (it reads header.* / site.footer_text from settings), so copying
-- would suddenly apply edits that never took effect. Non-homepage themes'
-- portal rows were likewise never rendered; all portal rows are dropped.

INSERT INTO settings (key, value, updated_at)
SELECT 'home.sections', tc.config, CAST(strftime('%s','now') AS INTEGER)
FROM theme_configs tc
WHERE tc.scope = 'portal' AND tc.key = 'sections'
  AND tc.theme_slug = COALESCE(
      (SELECT theme_slug FROM theme_assignments WHERE scope = 'homepage'),
      (SELECT theme_slug FROM theme_assignments WHERE scope = 'default'),
      'vanilla-base')
  AND NOT EXISTS (SELECT 1 FROM settings WHERE key = 'home.sections');

INSERT INTO settings (key, value, updated_at)
SELECT 'site.nav_links', tc.config, CAST(strftime('%s','now') AS INTEGER)
FROM theme_configs tc
WHERE tc.scope = 'portal' AND tc.key = 'nav_links'
  AND tc.theme_slug = COALESCE(
      (SELECT theme_slug FROM theme_assignments WHERE scope = 'homepage'),
      (SELECT theme_slug FROM theme_assignments WHERE scope = 'default'),
      'vanilla-base')
  AND NOT EXISTS (SELECT 1 FROM settings WHERE key = 'site.nav_links');

DELETE FROM theme_configs WHERE scope = 'portal';
