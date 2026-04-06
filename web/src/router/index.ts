import { createRouter, createWebHistory } from 'vue-router'
import { settingsSections } from '@/pages/settings/sections'
import { useAuth } from '@/composables/useAuth'

const router = createRouter({
  history: createWebHistory('/_kanri/'),
  routes: [
    // Public — no auth required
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

    // Authenticated routes
    {
      path: '/',
      redirect: '/dashboard',
    },
    {
      path: '/dashboard',
      name: 'dashboard',
      component: () => import('../pages/DashboardPage.vue'),
    },
    {
      path: '/posts',
      name: 'posts',
      component: () => import('../pages/ContentPage.vue'),
    },
    {
      path: '/content',
      redirect: '/posts',
    },
    {
      path: '/editor/:space?/:category?/:slug?',
      name: 'editor',
      component: () => import('../pages/EditorPage.vue'),
    },
    {
      path: '/spaces',
      name: 'spaces',
      component: () => import('../pages/SpacesPage.vue'),
    },
    {
      path: '/spaces/:slug',
      name: 'space-editor',
      component: () => import('../pages/SpaceEditorPage.vue'),
    },
    {
      path: '/library',
      name: 'library',
      component: () => import('../pages/LibraryPage.vue'),
    },
    {
      path: '/library/:name',
      name: 'library-editor',
      component: () => import('../pages/LibraryEditorPage.vue'),
    },
    {
      path: '/themes',
      name: 'themes',
      component: () => import('../pages/ThemesPage.vue'),
    },
    // Theme workspace routes
    {
      path: '/themes/:slug/style',
      name: 'theme-style',
      component: () => import('../pages/ThemeEditorPage.vue'),
    },
    {
      path: '/themes/:slug/components',
      name: 'theme-components',
      component: () => import('../pages/ComponentsPage.vue'),
    },
    {
      path: '/themes/:slug/components/:name',
      name: 'theme-component-editor',
      component: () => import('../pages/ComponentEditorPage.vue'),
    },
    {
      path: '/themes/:slug/portal',
      name: 'theme-portal',
      component: () => import('../pages/HomeSectionsPage.vue'),
    },
    // Redirect old /themes/:slug to /themes/:slug/style
    {
      path: '/themes/:slug',
      name: 'theme-editor',
      redirect: to => `/themes/${to.params.slug}/style`,
    },
    {
      path: '/layout',
      name: 'layout',
      component: () => import('../pages/LayoutPage.vue'),
    },
    // Redirects from old standalone routes to active theme workspace
    {
      path: '/home-sections',
      name: 'home-sections',
      redirect: () => '/themes',
    },
    {
      path: '/components',
      name: 'components',
      redirect: () => '/themes',
    },
    {
      path: '/components/:name',
      name: 'component-editor',
      redirect: () => '/themes',
    },
    {
      path: '/snippets',
      name: 'snippets',
      component: () => import('../pages/SnippetsPage.vue'),
    },
    {
      path: '/pages',
      name: 'pages',
      component: () => import('../pages/PagesPage.vue'),
    },
    {
      path: '/pages/:slug',
      name: 'page-editor',
      component: () => import('../pages/PageEditorPage.vue'),
    },
    {
      path: '/media',
      name: 'media',
      component: () => import('../pages/MediaPage.vue'),
    },
    {
      path: '/media/remix/:filename(.*)',
      name: 'remix-editor',
      component: () => import('../pages/RemixEditorPage.vue'),
    },
    {
      path: '/trash',
      name: 'trash',
      component: () => import('../pages/TrashPage.vue'),
    },
    {
      path: '/settings',
      component: () => import('../pages/SettingsPage.vue'),
      redirect: '/settings/general',
      children: [
        ...settingsSections.map(s => ({
          path: s.id,
          name: `settings-${s.id}`,
          component: s.component,
        })),
        // Legacy redirects for old tab URLs
        { path: 'site', redirect: '/settings/general' },
        { path: 'preferences', redirect: '/settings/general' },
        { path: 'editor', redirect: '/settings/content' },
        { path: 'invitations', redirect: '/invitations' },
        { path: 'crawlers', redirect: '/bot-protection' },
      ],
    },
    {
      path: '/invitations',
      name: 'invitations',
      component: () => import('../pages/InvitationsPage.vue'),
    },
    {
      path: '/bot-protection',
      name: 'bot-protection',
      component: () => import('../pages/BotProtectionPage.vue'),
    },
    {
      path: '/firewall',
      name: 'firewall',
      component: () => import('../pages/FirewallPage.vue'),
    },
    {
      path: '/users',
      name: 'users',
      component: () => import('../pages/UsersPage.vue'),
    },
    {
      path: '/audit',
      name: 'audit',
      component: () => import('../pages/AuditPage.vue'),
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
  ],
})

// Global navigation guard — redirect unauthenticated visitors to /login.
// useAuth() is a module-level singleton (not provide/inject), so it works
// outside component setup context.
router.beforeEach(async (to) => {
  if (to.meta.public) return // allow public routes through
  const { user, ensureLoaded } = useAuth()
  await ensureLoaded()
  if (!user.value) return '/login'
})

export { router }
