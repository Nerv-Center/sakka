import type { Atom } from './atom-types'

/**
 * All registered atoms. Order within a category determines sidebar position.
 *
 * Adding a new admin page = add an entry here. The route is generated
 * automatically by `buildBundleRoutes()`.
 */
export const atoms: Atom[] = [
  {
    id: 'dashboard',
    label: 'nav.dashboard',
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
    label: 'nav.posts',
    icon: 'i-carbon-document',
    category: 'content',
    requiredRole: 'user',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/ContentPage.vue'),
      editor: () => import('@/pages/editor-views/PostsEditorView.vue'),
    },
  },
  {
    id: 'media',
    label: 'nav.media',
    icon: 'i-carbon-image',
    category: 'content',
    requiredRole: 'user',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/MediaPage.vue'),
      editor: () => import('@/pages/editor-views/MediaEditorView.vue'),
    },
  },
  {
    id: 'library',
    label: 'nav.library',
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
    label: 'nav.spaces',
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
    label: 'nav.trash',
    icon: 'i-carbon-trash-can',
    category: 'content',
    // Backend GET /trash requires admin after the 2-tier migration.
    // Non-admin users who navigate here receive a 403.
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/TrashPage.vue'),
      editor: () => import('@/pages/editor-views/TrashEditorView.vue'),
    },
  },
  {
    id: 'themes',
    label: 'nav.themes',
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
    label: 'nav.addons',
    icon: 'i-carbon-plug',
    category: 'appearance',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/AddonsPage.vue'),
    },
  },
  {
    id: 'layout',
    label: 'nav.layout',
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
    label: 'nav.snippets',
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
    label: 'nav.pages',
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
    label: 'nav.settings',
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
    label: 'nav.users',
    icon: 'i-carbon-user-multiple',
    category: 'configure',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/UsersPage.vue'),
    },
  },
  {
    id: 'invitations',
    label: 'nav.invitations',
    icon: 'i-carbon-send-alt',
    category: 'configure',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/InvitationsPage.vue'),
    },
  },
  {
    id: 'bot-protection',
    label: 'nav.bot_protection',
    icon: 'i-carbon-bot',
    category: 'configure',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/BotProtectionPage.vue'),
    },
  },
  {
    id: 'firewall',
    label: 'nav.firewall',
    icon: 'i-carbon-security',
    category: 'configure',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/FirewallPage.vue'),
    },
  },
  {
    id: 'audit',
    label: 'nav.audit_log',
    icon: 'i-carbon-activity',
    category: 'configure',
    requiredRole: 'admin',
    ownScroll: true,
    views: {
      admin: () => import('@/pages/AuditPage.vue'),
    },
  },
]

/** Look up an atom by its ID. Returns undefined if not found. */
export function atomById(id: string): Atom | undefined {
  return atoms.find(a => a.id === id)
}
