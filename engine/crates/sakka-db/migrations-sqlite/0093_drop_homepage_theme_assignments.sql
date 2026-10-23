-- The homepage takes its theme from the site.homepage_theme setting only.
-- Older admin versions could store a theme_assignments row with scope
-- 'homepage', which nothing read; remove those rows.
DELETE FROM theme_assignments WHERE scope = 'homepage';
