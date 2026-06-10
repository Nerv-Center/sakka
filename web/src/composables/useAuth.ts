import { ref, computed } from 'vue'
import type { UserInfo } from '@/api/types'
import { Value } from '@sinclair/typebox/value'
import { UserInfo as UserInfoSchema } from '@/api/generated'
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
      if (res.ok) {
        const json: unknown = await res.json()
        const valid = Value.Check(UserInfoSchema, json)
        if (!valid) {
          // A 200 with the wrong shape (backend drift) — fail loudly rather
          // than rendering a blank identity. Not transient, so still cache it
          // below; a retry would hit the same drift.
          console.error('[auth] /api/auth/me failed validation — backend shape drift?', [...Value.Errors(UserInfoSchema, json)])
        }
        // Preserve zod-era sanitize-on-read: strip unknown keys so extra fields
        // from a buggy/hostile backend never reach reactive state. Clean mutates
        // the freshly-parsed json in place (it is unaliased here).
        if (valid) Value.Clean(UserInfoSchema, json)
        user.value = valid ? json : null
      } else {
        user.value = null
      }
      // Got a definitive answer (authenticated, 401 = logged out, or a drifted
      // 200): cache it so we don't refetch on every navigation.
      loaded = true
    } catch {
      // Transient network error (or a malformed JSON body) — leave `loaded`
      // false so the next ensureLoaded() retries instead of permanently caching
      // a null user, which would bounce a valid session to /login until reload.
      user.value = null
    }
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
