import type { RouteRecordRaw } from 'vue-router'
import type { Atom, Bundle, LazyComponent } from '@/atom-types'

/**
 * Generate Vue Router route records from atoms + bundles.
 *
 * One route per (bundle, atom) pair. Path is `/<bundle>/<atom>`.
 * View resolution: use the bundle's preferred view if the atom defines it,
 * otherwise fall back to the admin view (graceful degradation).
 */
export function buildBundleRoutes(
  atoms: Atom[],
  bundles: Record<string, Bundle>,
): RouteRecordRaw[] {
  const routes: RouteRecordRaw[] = []
  const byId = new Map(atoms.map(a => [a.id, a]))

  for (const bundle of Object.values(bundles)) {
    for (const atomId of bundle.atoms) {
      const atom = byId.get(atomId)
      if (!atom) continue // skip unknown atom IDs

      const preferred = atom.views[bundle.preferredView] as LazyComponent | undefined
      const component = preferred ?? atom.views.admin

      routes.push({
        path: `/${bundle.id}/${atom.id}`,
        name: `${bundle.id}-${atom.id}`,
        component,
        meta: {
          bundle: bundle.id,
          atom: atom.id,
          requiredRole: atom.requiredRole,
          ownScroll: atom.ownScroll,
        },
      })
    }
  }

  return routes
}
