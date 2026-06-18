import type { Bundle } from './atom-types'

/**
 * Built-in bundles for MVP. Admin-configurable bundle contents is V2.
 *
 * Order in `atoms[]` determines sidebar order within each category.
 */
export const bundles: Record<string, Bundle> = {
  // The site console. Rendered by the scope-primary shell (HybridShell) at
  // /admin/*. Non-admin contributors work in the shell's per-space surfaces
  // (/s/:space) and the /home home — there is no separate contributor bundle.
  admin: {
    id: 'admin',
    label: 'Admin',
    preferredView: 'admin',
    atoms: [
      'dashboard',
      'posts', 'media', 'library', 'spaces', 'trash',
      'themes', 'addons', 'components', 'portal', 'layout', 'snippets', 'pages',
      'settings', 'users', 'invitations', 'bot-protection', 'firewall', 'audit', 'baitai',
    ],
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
 * scope-primary shell (`/home`) — their home, with `/admin/*` locked off.
 * Admins keep their bundle landing (the admin console).
 */
export function landingForUser(
  user: { role?: string | null; default_bundle?: string | null } | null | undefined,
): string {
  if (user && user.role !== 'admin') return '/home'
  return user?.default_bundle ? bundleLandingPath(user.default_bundle) : '/admin/dashboard'
}
