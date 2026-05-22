import { ref, computed } from 'vue'
import type { UserInfo } from '@/api/types'
import { removeToken } from '@/utils/auth'

// Module-level singleton — shared across all components.
// Uses raw fetch() instead of request() to avoid circular dependency with
// router and to prevent infinite redirect loops (request() redirects to
// /login on 401, but useAuth is called from the login flow itself).
const user = ref<UserInfo | null>(null)
let loaded = false

export function useAuth() {
  async function loadUser(): Promise<void> {
    try {
      const res = await fetch('/api/auth/me', {
        credentials: 'include',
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
    await fetch('/api/auth/logout', {
      method: 'POST',
      credentials: 'include',
    }).catch(() => {})
    removeToken() // clean up stale localStorage entries
    // Notify cache modules to clear user-specific data before routing away.
    window.dispatchEvent(new Event('sakka:logout'))
    user.value = null
    loaded = false
    // Dynamic import avoids a circular dependency between composable ↔ router.
    import('../router').then(m => m.router.push('/login')).catch(() => {})
  }

  // Binary admin check — true only when the current user has system role 'admin'.
  // Use this everywhere instead of inlining `user.value?.role === 'admin'`.
  const isAdmin = computed(() => user.value?.role === 'admin')

  return { user, isAdmin, loadUser, ensureLoaded, logout }
}
