import { ref } from 'vue'
import type { UserInfo } from '@/api/types'
import { getToken, removeToken } from '@/utils/auth'

// Module-level singleton — shared across all components.
// Uses raw fetch() instead of request() to avoid circular dependency with
// router and to prevent infinite redirect loops (request() redirects to
// /login on 401, but useAuth is called from the login flow itself).
const user = ref<UserInfo | null>(null)
let loaded = false

export function useAuth() {
  async function loadUser(): Promise<void> {
    const token = getToken()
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
    const token = getToken()
    if (token) {
      await fetch('/api/auth/logout', {
        method: 'POST',
        headers: { Authorization: `Bearer ${token}` },
      }).catch(() => {})
    }
    removeToken()
    user.value = null
    loaded = false
    // Dynamic import avoids a circular dependency between composable ↔ router.
    import('../router').then(m => m.router.push('/login')).catch(() => {})
  }

  return { user, loadUser, ensureLoaded, logout }
}
