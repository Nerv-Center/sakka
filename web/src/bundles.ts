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

/** Default landing route for a bundle (first content atom). */
export function bundleLandingPath(bundleId: string): string {
  const bundle = bundles[bundleId]
  if (!bundle || bundle.atoms.length === 0) return '/admin/dashboard'
  return `/${bundle.id}/${bundle.atoms[0]}`
}
