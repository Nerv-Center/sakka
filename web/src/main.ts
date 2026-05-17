import { createApp } from 'vue'
import './base.css'
import './styles/admin-tokens.css'
import 'virtual:uno.css'
import App from './App.vue'
import { router } from './router'
import i18n from './i18n'
import { useAdminTheme } from './composables/useAdminTheme'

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

app.mount('#app')
