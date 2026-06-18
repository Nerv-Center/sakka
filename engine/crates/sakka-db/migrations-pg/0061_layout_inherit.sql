-- Layout values join the appearance cascade: a `layout.*` row now means "the
-- operator explicitly overrode this at instance scope"; absence means inherit
-- from the theme. Factory-seeded rows (updated_at = 0 — only pg ever inserted
-- them; the sqlite seeds were swallowed by INSERT OR IGNORE) were never
-- operator choices, so they revert to inheritance. Operator-saved rows
-- (updated_at > 0) keep their values as overrides.
DELETE FROM settings WHERE key LIKE 'layout.%' AND updated_at = 0;
