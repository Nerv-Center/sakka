import { createRouter, createWebHistory, type RouteRecordRaw } from 'vue-router'
import { settingsSections } from '@/pages/settings/sections'
import { useAuth } from '@/composables/useAuth'
import { atoms } from '@/atoms'
import { bundles, bundleLandingPath, landingForUser } from '@/bundles'
import { buildBundleRoutes } from './build-bundle-routes'
import { getMySpacePermission } from '@/api/client'

// Binary 2-tier check: 'admin' requires admin role; anything else ('user') is
// satisfied by any authenticated user. Legacy 5-tier role names are treated as
// 'user' — they are not admin. Mirrors BundleLayout.vue's userMeetsRole().
function hasRole(userRole: string | undefined, required: string): boolean {
  if (required === 'admin') {
    return userRole === 'admin'
  }
  // 'user' or any legacy value → any authenticated user passes
  return userRole !== undefined && userRole !== null && userRole !== ''
}

// Public routes — accessible without auth
const publicRoutes: RouteRecordRaw[] = [
  {
    path: '/login',
    name: 'login',
    component: () => import('../pages/LoginPage.vue'),
    meta: { public: true },
  },
  {
    path: '/register',
    name: 'register',
    component: () => import('../pages/RegisterPage.vue'),
    meta: { public: true },
  },
  {
    path: '/invite/:token',
    name: 'invite',
    component: () => import('../pages/InviteLandingPage.vue'),
    meta: { public: true },
  },
  {
    path: '/u/:identity',
    name: 'user-profile',
    component: () => import('../pages/UserProfilePage.vue'),
    meta: { public: true },
  },
]

// Compute the role-aware landing path. Authenticated users go to their
// own bundle's landing (admin -> /admin/dashboard, non-admin -> their
// bundle's first atom — typically /editor/posts). Unauthenticated users
// get /admin/dashboard, which the global auth guard will then redirect
// to /login. This avoids non-admin users hitting an admin-only path on
// `/` and getting bounced to login as if their session were invalid.
function landingForCurrentUser(): string {
  const { user } = useAuth()
  // Non-admins land on the scope-primary shell (/ng); admins keep the admin
  // console. Shared with LoginPage so login + `/` agree.
  return landingForUser(user.value)
}

// Bundle-agnostic authenticated routes — accessible from any bundle
const generalRoutes: RouteRecordRaw[] = [
  {
    path: '/',
    redirect: () => landingForCurrentUser(),
  },
  {
    path: '/profile',
    name: 'profile',
    component: () => import('../pages/ProfilePage.vue'),
  },
  {
    path: '/setup-mfa',
    name: 'setup-mfa',
    component: () => import('../pages/MfaSetupPage.vue'),
  },
  // Post-writing surface (renamed from /editor to avoid colliding with editor bundle).
  // Takes over the full viewport — no bundle sidebar, the editor is its own room.
  {
    path: '/write/:space?/:category?/:slug?',
    name: 'write',
    component: () => import('../pages/EditorPage.vue'),
    meta: { bareLayout: true },
  },
  // Next-Gen hybrid shell (scope-primary navigation) — flagged/parallel build.
  // Own chrome (bareLayout); any authenticated user. Not yet linked from nav.
  {
    path: '/ng',
    name: 'ng-shell',
    component: () => import('../ng/HybridShell.vue'),
    meta: { bareLayout: true },
  },
]

// Sub-routes specific to a single atom (settings sub-pages, content editors, etc.)
const atomSubRoutes: RouteRecordRaw[] = [
  // Admin spaces editor
  {
    path: '/admin/spaces/:slug',
    name: 'space-editor',
    component: () => import('../pages/SpaceEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  // Space management for space-admins (per-space gated — not system-admin)
  {
    path: '/spaces/:space/manage',
    name: 'space-manage',
    component: () => import('../pages/SpaceManagePage.vue'),
    meta: { requiredSpaceRole: 'space-admin', ownScroll: true },
  },
  // Admin library editor
  {
    path: '/admin/library/:name',
    name: 'library-editor',
    component: () => import('../pages/LibraryEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  // Admin theme workspace
  {
    path: '/admin/themes/:slug/style',
    name: 'theme-style',
    component: () => import('../pages/ThemeEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  {
    path: '/admin/themes/:slug/components',
    name: 'theme-components',
    component: () => import('../pages/ComponentsPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  {
    path: '/admin/themes/:slug/components/:name',
    name: 'theme-component-editor',
    component: () => import('../pages/ComponentEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  {
    path: '/admin/themes/:slug/portal',
    name: 'theme-portal',
    component: () => import('../pages/HomeSectionsPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  {
    path: '/admin/themes/:slug/edit',
    name: 'theme-edit',
    component: () => import('../pages/ThemeEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  {
    path: '/admin/themes/:slug',
    name: 'theme-workspace',
    component: () => import('../pages/ThemeDetailPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  // Admin pages editor
  {
    path: '/admin/pages/:slug',
    name: 'page-editor',
    component: () => import('../pages/PageEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  // Admin media remix editor
  {
    path: '/admin/media/remix/:filename(.*)',
    name: 'remix-editor',
    component: () => import('../pages/RemixEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  // Admin settings with sub-tabs
  {
    path: '/admin/settings',
    component: () => import('../pages/SettingsPage.vue'),
    redirect: '/admin/settings/general',
    meta: { ownScroll: true },
    children: [
      ...settingsSections.map(s => ({
        path: s.id,
        name: `settings-${s.id}`,
        component: s.component,
      })),
      { path: 'site', redirect: '/admin/settings/general' },
      { path: 'preferences', redirect: '/admin/settings/general' },
      { path: 'editor', redirect: '/admin/settings/content' },
      { path: 'invitations', redirect: '/admin/invitations' },
      { path: 'crawlers', redirect: '/admin/bot-protection' },
    ],
  },
]

// Legacy redirects — preserve old bookmarks under /<atom> by 301-ing them
// to /admin/<atom>. Old /editor/<space>/<category>/<slug> -> /write/...
// (the new /editor/ namespace belongs to the Editor bundle).
const legacyRedirects: RouteRecordRaw[] = [
  // Old post-editor paths: 3-segment, 2-segment.
  // Declared most-specific first so vue-router picks the right one.
  {
    path: '/editor/:space([^/]+)/:category([^/]+)/:slug([^/]+)',
    redirect: to => ({
      path: `/write/${to.params.space}/${to.params.category}/${to.params.slug}`,
    }),
  },
  {
    path: '/editor/:space([^/]+)/:category([^/]+)',
    redirect: to => ({
      path: `/write/${to.params.space}/${to.params.category}`,
    }),
  },
  // Single-segment legacy paths -> /admin/...
  { path: '/dashboard', redirect: '/admin/dashboard' },
  { path: '/posts', redirect: '/admin/posts' },
  { path: '/content', redirect: '/admin/posts' },
  { path: '/media', redirect: '/admin/media' },
  { path: '/library', redirect: '/admin/library' },
  { path: '/spaces', redirect: '/admin/spaces' },
  { path: '/trash', redirect: '/admin/trash' },
  { path: '/themes', redirect: '/admin/themes' },
  // Sub-paths too: /themes/:slug(/...) -> /admin/themes/:slug(/...) so legacy
  // theme links (ThemesPage cards, component/space editors) resolve.
  {
    path: '/themes/:pathMatch(.*)*',
    redirect: (to) => `/admin/themes/${(to.params.pathMatch as string[]).join('/')}`,
  },
  { path: '/layout', redirect: '/admin/layout' },
  { path: '/snippets', redirect: '/admin/snippets' },
  { path: '/pages', redirect: '/admin/pages' },
  { path: '/settings', redirect: '/admin/settings' },
  { path: '/users', redirect: '/admin/users' },
  { path: '/invitations', redirect: '/admin/invitations' },
  { path: '/bot-protection', redirect: '/admin/bot-protection' },
  { path: '/firewall', redirect: '/admin/firewall' },
  { path: '/audit', redirect: '/admin/audit' },
  // Legacy redirects from /home-sections, /components, etc. -> /admin/themes
  { path: '/home-sections', redirect: '/admin/themes' },
  { path: '/components', redirect: '/admin/themes' },
]

const router = createRouter({
  history: createWebHistory('/_kanri/'),
  routes: [
    ...publicRoutes,
    ...generalRoutes,
    ...atomSubRoutes,
    ...buildBundleRoutes(atoms, bundles),
    ...legacyRedirects,
  ],
})

// Global navigation guard:
// - public routes pass through
// - unauthenticated -> /login
// - authenticated user without required role -> redirect to their default bundle
router.beforeEach(async (to) => {
  if (to.meta.public) return

  const { user, ensureLoaded } = useAuth()
  await ensureLoaded()
  if (!user.value) return '/login'
  const u = user.value
  // A role-gate violation sends non-admins to their /ng home (so a non-admin
  // hitting any /admin/* route lands on the scope-primary shell, not login or
  // a dead end); admins fall back to their bundle landing.
  const fallback = () => (u.role !== 'admin' ? '/ng' : (u.default_bundle ? bundleLandingPath(u.default_bundle) : '/login'))

  const requiredRole = to.meta.requiredRole as string | undefined
  if (requiredRole && !hasRole(u.role, requiredRole)) return fallback()

  // Per-space role gate (e.g. space-admin of the route's space). System admins
  // always pass; otherwise verify the caller's per-space role for that space.
  const requiredSpaceRole = to.meta.requiredSpaceRole as string | undefined
  if (requiredSpaceRole && !hasRole(u.role, 'admin')) {
    const space = to.params.space as string | undefined
    if (!space) return fallback()
    try {
      const perm = await getMySpacePermission(space)
      if (perm.role !== requiredSpaceRole) return fallback()
    } catch {
      return fallback()
    }
  }
})

export { router }
