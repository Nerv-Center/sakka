import { createApp } from 'vue'
import './base.css'
import 'virtual:uno.css'
import App from './App.vue'
import { router } from './router'

// Rewrite /invite/:token to /_kanri/invite/:token so the SPA router matches.
// The component restores the clean URL after mount.
if (window.location.pathname.startsWith('/invite/')) {
  window.history.replaceState(null, '', '/_kanri' + window.location.pathname + window.location.search)
}

const app = createApp(App)
app.use(router)
app.mount('#app')
