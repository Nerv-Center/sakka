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
      'themes', 'layout', 'snippets', 'pages',
      'settings', 'users', 'invitations', 'bot-protection', 'firewall', 'audit',
    ],
  },
  // Note: 'editor' here is a workspace/bundle label, not a system role.
  // Under the 2-tier model there is no 'editor' system role — only 'admin'
  // and 'user'. All atoms in this bundle use requiredRole: 'user' or 'admin'.
  // Renaming this bundle ID (to e.g. 'contributor') would require updating
  // BundleId in atom-types.ts, routing, and tests — deferred as a cosmetic
  // rename separate from the security-critical 2-tier migration.
  editor: {
    id: 'editor',
    label: 'Editor',
    preferredView: 'editor',
    atoms: ['posts', 'media', 'trash'],
    // Primary landing: take the user directly to the focused writing surface.
    // The atoms array is kept as an admin escape hatch — direct URL navigation
    // (e.g. /editor/posts) still works. The sidebar is bypassed for typical
    // writers who want to land in the editor immediately.
    directRoute: '/write',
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
