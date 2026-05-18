import { createApp } from 'vue'
import './base.css'
import './styles/admin-tokens.css'
import 'virtual:uno.css'
import App from './App.vue'
import { router } from './router'
import i18n from './i18n'
import { useAdminTheme, syncAdminThemeFromApi } from './composables/useAdminTheme'
import { syncEditorThemeFromApi } from './composables/useEditorTheme'

// Rewrite /invite/:token to /_kanri/invite/:token so the SPA router matches.
// The component restores the clean URL after mount.
if (window.location.pathname.startsWith('/invite/')) {
  window.history.replaceState(null, '', '/_kanri' + window.location.pathname + window.location.search)
}

const app = createApp(App)
app.use(router)
app.use(i18n)

// Initialize admin theme — sets data-admin-theme + applies user seed
// before the first paint, avoiding a flash of default-themed UI.
useAdminTheme()

// Wait for the router to resolve the initial URL before mounting.
// Otherwise App.vue runs its layout-decision computed (BundleLayout
// vs RouterView, gated on route.meta.bareLayout) BEFORE the route
// resolves, and we flash the classical CMS chrome for a frame on
// editor / write routes before the bare layout takes over.
router.isReady().then(() => {
  app.mount('#app')

  // After mount, fire-and-forget a backend sync. localStorage was
  // already applied synchronously above; this catches up any prefs
  // the user has saved on another device. Silently no-ops if the
  // user isn't logged in.
  void syncAdminThemeFromApi()
  void syncEditorThemeFromApi()
})
