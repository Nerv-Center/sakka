import type { Atom } from './atom-types'

/**
 * All registered atoms. Order within a category determines sidebar position.
 *
 * Adding a new admin page = add an entry here. The route is generated
 * automatically by `buildBundleRoutes()`.
 */
export const atoms: Atom[] = [
  { id: 'investigations', icon: 'i-carbon-security', category: 'configure', requiredRole: 'admin', ownScroll: true, views: { admin: () => import('@/pages/investigations/InvestigationsPage.vue') } },
  {
    id: 'dashboard',
    icon: 'i-carbon-dashboard',
    category: 'system',
    // Any authenticated user (not admin-only): dashboard is for contributors too.
    requiredRole: 'user',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/DashboardPage.vue'),
    },
  },
  {
    id: 'posts',
    icon: 'i-carbon-document',
    category: 'content',
    requiredRole: 'user',
    // PostsPanel is block content (no flex-1 inner-scroll region): the shell
    // surface scrolls it, matching /s/:space/posts. ownScroll would collapse it.
    ownScroll: false,
    views: {
      admin: () => import('@/pages/PostsPage.vue'),
    },
  },
  {
    id: 'media',
    icon: 'i-carbon-image',
    category: 'content',
    requiredRole: 'user',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/MediaPage.vue'),
    },
  },
  {
    id: 'library',
    icon: 'i-carbon-catalog',
    category: 'content',
    requiredRole: 'user',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/LibraryPage.vue'),
    },
  },
  {
    id: 'spaces',
    icon: 'i-carbon-categories',
    category: 'content',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/SpacesPage.vue'),
    },
  },
  {
    id: 'trash',
    icon: 'i-carbon-trash-can',
    category: 'content',
    // Backend GET /trash requires admin after the 2-tier migration.
    // Non-admin users who navigate here receive a 403.
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/TrashPage.vue'),
    },
  },
  {
    id: 'themes',
    icon: 'i-carbon-paint-brush',
    category: 'appearance',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/ThemesPage.vue'),
    },
  },
  {
    id: 'addons',
    icon: 'i-carbon-plug',
    category: 'appearance',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/AddonsPage.vue'),
    },
  },
  {
    // Top-level entry for the default theme's portal (home sections, nav
    // links); also mounts per-theme in the workspace. Logo/footer/admin-bar
    // fields moved to Settings -> Branding; this page keeps a read-only
    // preview of them plus nav link editing.
    id: 'portal',
    icon: 'i-carbon-home',
    category: 'appearance',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/HomeSectionsPage.vue'),
    },
  },
  {
    id: 'layout',
    icon: 'i-carbon-grid',
    category: 'appearance',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/LayoutPage.vue'),
    },
  },
  {
    id: 'snippets',
    icon: 'i-carbon-terminal',
    category: 'appearance',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/SnippetsPage.vue'),
    },
  },
  {
    id: 'pages',
    icon: 'i-carbon-document-blank',
    category: 'appearance',
    // Pages editing is a contributor feature; not admin-only.
    requiredRole: 'user',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/PagesPage.vue'),
    },
  },
  {
    id: 'settings',
    icon: 'i-carbon-settings',
    category: 'configure',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/SettingsPage.vue'),
    },
  },
  {
    id: 'users',
    icon: 'i-carbon-user-multiple',
    category: 'configure',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/MembersPage.vue'),
    },
  },
  {
    id: 'invitations',
    icon: 'i-carbon-send-alt',
    category: 'configure',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/InvitationsPage.vue'),
    },
  },
  {
    id: 'firewall',
    icon: 'i-carbon-security',
    category: 'configure',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/FirewallPage.vue'),
    },
  },
  {
    id: 'logs',
    icon: 'i-carbon-catalog',
    category: 'configure',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/LogsPage.vue'),
    },
  },
    {
      id: 'baitai',
      icon: 'i-carbon-task',
      category: 'content',
    requiredRole: 'admin',
    // Owns its own scroll: the dockable detail panel requires flex layout that
    // the shell scroll would collapse.
    ownScroll: true,
    views: {
      admin: () => import('@/pages/BaitaiPage.vue'),
    },
  },
]

/** Look up an atom by its ID. Returns undefined if not found. */
export function atomById(id: string): Atom | undefined {
  return atoms.find(a => a.id === id)
}
