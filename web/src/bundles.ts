import type { Bundle } from './atom-types'

/**
 * Built-in bundles for MVP. Admin-configurable bundle contents is V2.
 *
 * Order in `atoms[]` determines sidebar order within each category.
 */
export const bundles: Record<string, Bundle> = {
  admin: {
    id: 'admin',
    label: 'Admin',
    preferredView: 'admin',
    atoms: [
      'dashboard',
      'posts', 'media', 'library', 'spaces', 'trash',
      'themes', 'addons', 'layout', 'snippets', 'pages',
      'settings', 'users', 'invitations', 'bot-protection', 'firewall', 'audit',
    ],
  },
  // Note: 'editor' here is a workspace/bundle label, not a system role.
  // Under the 2-tier model there is no 'editor' system role — only 'admin'
  // and 'user'. All atoms in this bundle use requiredRole: 'user' or 'admin'.
  // Renaming this bundle ID (to e.g. 'contributor') would require updating
  // BundleId in atom-types.ts, routing, and tests — deferred as a cosmetic
  // rename separate from the security-critical 2-tier migration.
  //
  // Lands on the first atom (/editor/posts) — the posts list, not directly
  // into the editor. Landing inside the editor (/write) broke navigation:
  // the Back button on /write computes its target from the user's landing
  // bundle, so editor-bundle users got Back -> /write -> no-op (the current
  // page). A posts list is also a more useful starting point than a blank
  // editor draft on every login.
  editor: {
    id: 'editor',
    label: 'Editor',
    preferredView: 'editor',
    atoms: ['posts', 'media', 'trash'],
  },
}

/** Look up a bundle by ID. */
export function bundleById(id: string): Bundle | undefined {
  return bundles[id]
}

/** Default landing route for a bundle.
 *
 * When the bundle declares a `directRoute`, that is returned so the user lands
 * on the focused surface (e.g. /write for the editor bundle) instead of the
 * first atom in the sidebar. Falls back to the first atom when no directRoute
 * is set, which is the admin bundle's behavior. */
export function bundleLandingPath(bundleId: string): string {
  const bundle = bundles[bundleId]
  if (!bundle) return '/admin/dashboard'
  if (bundle.directRoute) return bundle.directRoute
  if (bundle.atoms.length === 0) return '/admin/dashboard'
  return `/${bundle.id}/${bundle.atoms[0]}`
}

/**
 * Where a user lands after login and on `/`. Non-admins go to the
 * scope-primary shell (`/ng`) — their home, with `/admin/*` locked off.
 * Admins keep their bundle landing (the admin console).
 */
export function landingForUser(
  user: { role?: string | null; default_bundle?: string | null } | null | undefined,
): string {
  if (user && user.role !== 'admin') return '/ng'
  return user?.default_bundle ? bundleLandingPath(user.default_bundle) : '/admin/dashboard'
}
