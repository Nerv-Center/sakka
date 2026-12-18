import { useOperator } from '@/composables/useOperator'
import { requiresOperator } from './operator-routes'
import { createRouter, createWebHistory, type RouteLocationNormalized, type RouteRecordRaw } from 'vue-router'
import { getSettings } from '@/api/client'
import { settingsSections } from '@/pages/settings/sections'
import { instanceFieldDestination, spaceFieldDestination } from '@/settings/field-destination'
import { useAuth } from '@/composables/useAuth'
import { atoms } from '@/atoms'
import { bundles, bundleLandingPath, landingForUser } from '@/bundles'
import { buildBundleRoutes } from './build-bundle-routes'
import { isUserSettingsSectionId, type UserSettingsSectionId } from '@/settings/user-sections'

// Binary 2-tier check: 'admin' requires admin role; anything else ('user') is
// satisfied by any authenticated user. Legacy 5-tier role names are treated as
// 'user' — they are not admin.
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

// Compute the role-aware landing path. Admins land under /admin/*; non-admins
// land on the scope-primary shell (/home). Unauthenticated users get
// /admin/dashboard, which the global auth guard then redirects to /login. This
// avoids non-admin users hitting an admin-only path on `/` and getting bounced
// to login as if their session were invalid.
function landingForCurrentUser(): string {
  const { user } = useAuth()
  // Non-admins land on the scope-primary shell (/home); admins keep the admin
  // console. Shared with LoginPage so login + `/` agree.
  return landingForUser(user.value)
}

// The user settings page opens on the section named in the `section` query
// (written there by the page when a section is shown), else on the route's
// own section.
function userSettingsProps(route: RouteLocationNormalized, fallback: UserSettingsSectionId) {
  const section = route.query.section
  return { initialSection: isUserSettingsSectionId(section) ? section : fallback }
}

// Bundle-agnostic authenticated routes — accessible from any bundle
const generalRoutes: RouteRecordRaw[] = [
  {
    path: '/',
    redirect: () => landingForCurrentUser(),
  },
  // The user's own settings page, opened on its Profile section. Shares the
  // page with /settings/editor below.
  {
    path: '/profile',
    name: 'profile',
    component: () => import('../pages/UserSettingsPage.vue'),
    props: route => userSettingsProps(route, 'profile'),
    meta: { ownScroll: true },
  },
  {
    path: '/setup-mfa',
    name: 'setup-mfa',
    component: () => import('../pages/MfaSetupPage.vue'),
  },
  // The user's own settings page (Profile, Layout, Editor, Appearance,
  // Accessibility), opened on its Layout section. Same page as /profile, so
  // following a link between the two keeps the page and switches the
  // section. Any authenticated user, no requiredRole. ownScroll because the
  // page roots on a flex-1 overflow-y-auto element, same as SettingsPage.vue.
  // App.vue's isShellRoute and shell-nav-map.ts's resolveNav special-case
  // both paths so they render inside the scope-primary shell as account
  // pages (rail + page only, no domain tabs).
  {
    path: '/settings/editor',
    name: 'editor-settings',
    component: () => import('../pages/UserSettingsPage.vue'),
    props: route => userSettingsProps(route, 'layout'),
    meta: { ownScroll: true },
  },
  // Post-writing surface (renamed from /editor to avoid colliding with editor bundle).
  // Takes over the full viewport — no bundle sidebar, the editor is its own room.
  {
    path: '/write/:space?/:category?/:slug?',
    name: 'write',
    component: () => import('../pages/editor/EditorGateway.vue'),
    // The post page keeps itself open after a 401 while it is shown; the Typst editor sends the author to sign in.
    meta: { bareLayout: true },
  },
  // The non-admin home renders inside the scope-primary shell (rail + chrome),
  // so it is NOT bareLayout. App.vue routes it to HybridShell via isShellRoute.
  { path: '/home', name: 'home', component: () => import('../kanri/NonAdminHome.vue') },
  { path: '/s/:space/:view(pages)/:key', name: 'space-page-editor', component: () => import('../kanri/SpaceView.vue'), meta: { ownScroll: true } },
  { path: '/s/:space/:view(media-tags)/:key', name: 'space-media-tags-editor', component: () => import('../kanri/SpaceView.vue') },
  {
    // NOT ownScroll: the space panels (Overview/Posts/Media/Write/Settings) are
    // block content, so the shell surface scrolls them. (ownScroll is for pages
    // that root on a flex-1 inner-scroll element, e.g. the editors.)
    path: '/s/:space/:view?',
    name: 'space-view',
    component: () => import('../kanri/SpaceView.vue'),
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
  // Spaces live in the scope-primary shell at /s/<space>. Redirect the old
  // per-space URLs: the bare one to the space home, /manage to its Settings
  // view.
  {
    path: '/spaces/:space',
    redirect: to => `/s/${to.params.space}`,
  },
  {
    path: '/spaces/:space/manage',
    redirect: to => `/s/${to.params.space}/settings`,
  },
  // Admin library editor
  {
    path: '/admin/library/:name',
    name: 'library-editor',
    component: () => import('../pages/LibraryEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  // The default theme's components. Redirect into that theme's workspace, so
  // the URL names the theme being edited and the shell highlights Themes.
  {
    path: '/admin/components',
    // vue-router requires a component; the guard below always redirects.
    component: () => import('../pages/ComponentsPage.vue'),
    meta: { requiredRole: 'admin' },
    beforeEnter: async () => {
      const settings = await getSettings().catch(() => null)
      if (!settings) return '/admin/themes'
      return `/admin/themes/${settings.config.default_theme ?? 'vanilla-base'}/components`
    },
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
  // The home Portal is one document for the site, not one per theme.
  { path: '/admin/themes/:slug/portal', redirect: '/admin/portal' },
  {
    path: '/admin/themes/:slug/edit',
    name: 'theme-edit',
    component: () => import('../pages/ThemeEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  {
    path: '/admin/themes/:slug/cards/:key',
    name: 'theme-card-editor',
    component: () => import('../pages/CardEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true },
  },
  {
    path: '/admin/themes/:slug/sections/:key',
    name: 'theme-section-editor',
    component: () => import('../pages/SectionEditorPage.vue'),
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
    path: '/admin/sidebars/:slug',
    name: 'sidebar-editor',
    component: () => import('../pages/SidebarEditorPage.vue'),
    meta: { requiredRole: 'admin', ownScroll: true, atom: 'pages' },
  },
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
    meta: { requiredRole: 'admin', ownScroll: true },
    children: [
      ...settingsSections.map(s => ({
        path: s.id,
        name: `settings-${s.id}`,
        component: s.component,
      })),
      { path: 'tag-lists/:list', name: 'settings-tag-list', component: () => import('../pages/settings/TagListsSettings.vue') },
      { path: 'site', redirect: '/admin/settings/general' },
      { path: 'preferences', redirect: '/admin/settings/general' },
      { path: 'editor', redirect: '/admin/settings/content' },
      { path: 'invitations', redirect: '/admin/invitations' },
      { path: 'crawlers', redirect: '/admin/settings/bot-protection' },
    ],
  },
  // Admin firewall with tabs (dashboard/rules/automated) — all three routes
  // point at the SAME page component; FirewallPage.vue reads
  // `route.meta.fwTab` itself to decide which tab body to render, so there's
  // no nested RouterView here (unlike /admin/settings above, whose children
  // each carry a different section component). The dashboard child uses the
  // empty path '' so it renders AT /admin/firewall itself (verified: a
  // componentless parent + an empty-path child renders through the app's
  // single top-level RouterView with no redirect hop and no extra URL
  // segment) — the routes are exactly /admin/firewall,
  // /admin/firewall/rules, /admin/firewall/automated, no /dashboard suffix.
  // This static entry is registered before buildBundleRoutes(atoms, bundles)
  // below, so it wins over the atom-generated single-path /admin/firewall
  // route for the same reason /admin/settings' entry above wins over its own
  // atom route. `requiredRole`/`ownScroll` mirror the 'firewall' atom in
  // atoms.ts (which this static entry shadows) so the role gate and the
  // shell's own-scroll layout stay exactly as strict as before this route
  // grew tabs.
  {
    path: '/admin/firewall',
    children: [
      { path: '', name: 'admin-firewall-dashboard', component: () => import('../pages/FirewallPage.vue'), meta: { fwTab: 'dashboard', requiredRole: 'admin', ownScroll: true } },
      { path: 'rules', name: 'admin-firewall-rules', component: () => import('../pages/FirewallPage.vue'), meta: { fwTab: 'rules', requiredRole: 'admin', ownScroll: true } },
      { path: 'automated', name: 'admin-firewall-automated', component: () => import('../pages/FirewallPage.vue'), meta: { fwTab: 'automated', requiredRole: 'admin', ownScroll: true } },
    ],
  },
  // Bot Protection joined the settings hub; the atom that generated
  // /admin/bot-protection is gone, so this preserves old admin links.
  { path: '/admin/bot-protection', redirect: '/admin/settings/bot-protection' },
  // The standalone Audit Log page folded into the unified Logs page; preserve
  // old admin links.
  { path: '/admin/audit', redirect: '/admin/logs' },
]

// Legacy redirects — preserve old bookmarks under /<atom> by 301-ing them
// to /admin/<atom>. Old /editor/<space>/<category>/<slug> -> /write/...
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
  // The contributor "editor" bundle was retired; its single-segment atom
  // landings now route to the user's role-aware home. (Post deep-links above
  // are 2-/3-segment and match first.)
  { path: '/editor/posts', redirect: '/' },
  { path: '/editor/media', redirect: '/' },
  { path: '/editor/trash', redirect: '/' },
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
  { path: '/bot-protection', redirect: '/admin/settings/bot-protection' },
  { path: '/firewall', redirect: '/admin/firewall' },
  { path: '/audit', redirect: '/admin/logs' },
  // /home-sections leads to the site home's Portal document. /components
  // opens the default theme's components through /admin/components.
  { path: '/home-sections', redirect: '/admin/portal' },
  { path: '/components', redirect: '/admin/components' },
  // Sub-paths too: /pages/:slug and /library/:name -> /admin/... so the page
  // editor links (PagesPage rows + create flow) and the module editor links
  // (LibraryPage cards) resolve, mirroring the /themes/* catch-all above.
  {
    path: '/pages/:pathMatch(.*)*',
    redirect: (to) => `/admin/pages/${(to.params.pathMatch as string[]).join('/')}`,
  },
  {
    path: '/library/:pathMatch(.*)*',
    redirect: (to) => `/admin/library/${(to.params.pathMatch as string[]).join('/')}`,
  },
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
// - the server could not say who is signed in -> the page opens, and App shows
//   SignInCheckFailed in its place (see the afterEach below)
// - authenticated user without required role -> redirect to their default bundle
router.beforeEach(async (to) => {
  if (to.meta.public) return

  const { user, ensureLoaded, checkFailure } = useAuth()
  await ensureLoaded()
  if (!user.value) return checkFailure.value ? true : '/login'
  const u = user.value
  // A role-gate violation sends non-admins to their /home (so a non-admin
  // hitting any /admin/* route lands on the scope-primary shell, not login or
  // a dead end); admins fall back to their bundle landing.
  const fallback = () => (u.role !== 'admin' ? '/home' : (u.default_bundle ? bundleLandingPath(u.default_bundle) : '/login'))

  const requiredRole = to.meta.requiredRole as string | undefined
  if (requiredRole && !hasRole(u.role, requiredRole)) return fallback()
  if (requiresOperator(to.path)) {
    const { isOperator, refreshOperator } = useOperator(false)
    await refreshOperator(true)
    if (!isOperator.value) return '/admin/dashboard'
  }
  const destination = instanceFieldDestination(to.path, to.hash) ?? spaceFieldDestination(to.path, to.hash)
  if (destination && destination !== to.path + to.hash) return { ...router.resolve(destination), query: to.query }
})

// A page that opened with no user opened only because the sign-in check
// failed: the guard sends every other signed-out visit to /login. Recording it
// here, once the page is current, keeps App from drawing that page.
router.afterEach((to, _from, failure) => {
  if (failure) return
  const { user, checkFailedOnPage } = useAuth()
  checkFailedOnPage.value = !to.meta.public && !user.value
})

export { router }
