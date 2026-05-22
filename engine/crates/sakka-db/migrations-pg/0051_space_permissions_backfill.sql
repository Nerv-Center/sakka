-- Backfill space_permissions for existing spaces that have zero rows.
--
-- Context: the write-path RBAC "open access when no rows" shortcut has been
-- removed. Any space with no space_permissions rows would now be completely
-- inaccessible. This migration inserts a space-admin row for the first admin
-- user (lowest id where role = 'admin') for each space that currently has no
-- permission rows at all.
--
-- Safe to run multiple times: ON CONFLICT DO NOTHING ensures idempotency.

INSERT INTO space_permissions (user_id, space_slug, role)
SELECT
    (SELECT id FROM users WHERE role = 'admin' ORDER BY id ASC LIMIT 1) AS user_id,
    s.slug AS space_slug,
    'space-admin' AS role
FROM spaces s
WHERE NOT EXISTS (
    SELECT 1 FROM space_permissions sp WHERE sp.space_slug = s.slug
)
  AND EXISTS (SELECT 1 FROM users WHERE role = 'admin')
ON CONFLICT (user_id, space_slug) DO NOTHING;
