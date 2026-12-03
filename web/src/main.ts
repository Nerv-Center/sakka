import { createApp } from 'vue'
import { MoodWeb } from 'mood-web/vue'
import './base.css'
import './styles/admin-tokens.css'
import 'mood-web/presets/flat/skin.css'
import './styles/mood-aliases.css'
import 'virtual:uno.css'
import App from './App.vue'
import i18n from './i18n'
import { useAdminTheme, syncAdminThemeFromApi } from './composables/useAdminTheme'
import { syncEditorThemeFromApi } from './composables/useEditorTheme'

// Rewrite /invite/:token to /_kanri/invite/:token so the SPA router matches.
// The component restores the clean URL after mount.
if (window.location.pathname.startsWith('/invite/')) {
  window.history.replaceState(null, '', '/_kanri' + window.location.pathname + window.location.search)
}

const app = createApp(App)
// Tracks presses from startup, so a dialog finds its opener in Safari.
app.use(MoodWeb)
// Auth redirects also load the router asynchronously, keeping auth independent
// of router initialization. Initialize history after the invite URL rewrite.
void import('./router').then(({ router }) => {
  app.use(router)
  app.use(i18n)

  // Initialize admin theme — sets data-admin-theme + applies user seed
  // before the first paint, avoiding a flash of default-themed UI.
  useAdminTheme()

  // Wait for the router to resolve the initial URL before mounting.
  // Otherwise App.vue runs its layout-decision computed (HybridShell
  // vs RouterView, gated on route.meta + path) BEFORE the route
  // resolves, and we flash the wrong chrome for a frame on bare
  // routes (editor / write) before the bare layout takes over.
  router.isReady().then(() => {
    app.mount('#app')

    // After mount, fire-and-forget a backend sync. localStorage was
    // already applied synchronously above; this catches up any prefs
    // the user has saved on another device. Silently no-ops if the
    // user isn't logged in.
    void syncAdminThemeFromApi()
    void syncEditorThemeFromApi()
  })
})
