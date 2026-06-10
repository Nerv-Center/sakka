import { describe, it, expect } from 'vitest'
import { buildBundleRoutes } from './build-bundle-routes'
import type { Atom, Bundle } from '@/atom-types'

const stubComponent = () => Promise.resolve({ default: { template: '<div />' } })

const mockAtoms: Atom[] = [
  {
    id: 'posts',
    label: 'nav.posts',
    icon: 'i-x',
    category: 'content',
    requiredRole: 'user',
    views: { admin: stubComponent, editor: stubComponent },
  },
  {
    id: 'firewall',
    label: 'nav.firewall',
    icon: 'i-x',
    category: 'configure',
    requiredRole: 'admin',
    views: { admin: stubComponent },
  },
]

const mockBundles: Record<string, Bundle> = {
  admin: {
    id: 'admin', label: 'Admin', preferredView: 'admin',
    atoms: ['posts', 'firewall'],
  },
  editor: {
    id: 'editor', label: 'Editor', preferredView: 'editor',
    atoms: ['posts', 'firewall'], // firewall in editor falls back to admin view
  },
}

describe('buildBundleRoutes', () => {
  it('generates one route per (bundle, atom) pair', () => {
    const routes = buildBundleRoutes(mockAtoms, mockBundles)
    expect(routes).toHaveLength(4)
  })

  it('uses /<bundle>/<atom> path format', () => {
    const routes = buildBundleRoutes(mockAtoms, mockBundles)
    const paths = routes.map(r => r.path)
    expect(paths).toContain('/admin/posts')
    expect(paths).toContain('/admin/firewall')
    expect(paths).toContain('/editor/posts')
    expect(paths).toContain('/editor/firewall')
  })

  it('uses bundle preferredView when atom has it', () => {
    const routes = buildBundleRoutes(mockAtoms, mockBundles)
    const editorPosts = routes.find(r => r.path === '/editor/posts')
    expect(editorPosts).toBeDefined()
    // Component should be the editor view, not the admin view
    expect(editorPosts!.component).toBe(mockAtoms[0]!.views.editor)
  })

  it('falls back to admin view when atom lacks the preferred view', () => {
    const routes = buildBundleRoutes(mockAtoms, mockBundles)
    const editorFirewall = routes.find(r => r.path === '/editor/firewall')
    expect(editorFirewall).toBeDefined()
    // Firewall has no editor view, so it falls back to admin
    expect(editorFirewall!.component).toBe(mockAtoms[1]!.views.admin)
  })

  it('sets route meta with bundle, atom, and requiredRole', () => {
    const routes = buildBundleRoutes(mockAtoms, mockBundles)
    // Use a contributor-bundle route: the atom role passes through unchanged.
    const editorPosts = routes.find(r => r.path === '/editor/posts')
    expect(editorPosts!.meta).toEqual({
      bundle: 'editor',
      atom: 'posts',
      requiredRole: 'user',
    })
  })

  it('locks the admin bundle to admin even for user-role atoms (leak-close)', () => {
    const routes = buildBundleRoutes(mockAtoms, mockBundles)
    // /admin/posts derives from a requiredRole:'user' atom, but the admin
    // bundle is the site console — every admin route requires admin, so a
    // non-admin who lands here is bounced by the router guard.
    expect(routes.find(r => r.path === '/admin/posts')!.meta!.requiredRole).toBe('admin')
    expect(routes.find(r => r.path === '/admin/firewall')!.meta!.requiredRole).toBe('admin')
    // The shared atom stays 'user' in contributor bundles (e.g. /editor/posts).
    expect(routes.find(r => r.path === '/editor/posts')!.meta!.requiredRole).toBe('user')
  })

  it('skips atoms that do not exist in the registry', () => {
    const bundleWithBadAtom: Record<string, Bundle> = {
      admin: { id: 'admin', label: 'Admin', preferredView: 'admin', atoms: ['posts', 'ghost'] },
    }
    const routes = buildBundleRoutes(mockAtoms, bundleWithBadAtom)
    expect(routes).toHaveLength(1)
    expect(routes[0]!.path).toBe('/admin/posts')
  })

  it('assigns deterministic route names', () => {
    const routes = buildBundleRoutes(mockAtoms, mockBundles)
    const names = routes.map(r => r.name)
    expect(names).toContain('admin-posts')
    expect(names).toContain('editor-firewall')
  })
})
