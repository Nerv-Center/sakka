import { ref } from 'vue'
import type { UserInfo } from '../api/types'

// Module-level singleton — shared across all components.
const user = ref<UserInfo | null>(null)
let loaded = false

export function useAuth() {
  async function loadUser(): Promise<void> {
    const token = localStorage.getItem('sakka_token')
    if (!token) {
      user.value = null
      loaded = true
      return
    }
    try {
      const res = await fetch('/api/auth/me', {
        headers: { Authorization: `Bearer ${token}` },
      })
      user.value = res.ok ? await res.json() : null
    } catch {
      user.value = null
    }
    loaded = true
  }

  async function ensureLoaded(): Promise<void> {
    if (!loaded) await loadUser()
  }

  async function logout(): Promise<void> {
    const token = localStorage.getItem('sakka_token')
    if (token) {
      await fetch('/api/auth/logout', {
        method: 'POST',
        headers: { Authorization: `Bearer ${token}` },
      }).catch(() => {})
    }
    localStorage.removeItem('sakka_token')
    user.value = null
    loaded = false
    // Dynamic import avoids a circular dependency between composable ↔ router.
    import('../router').then(m => m.router.push('/login')).catch(() => {})
  }

  return { user, loadUser, ensureLoaded, logout }
}
