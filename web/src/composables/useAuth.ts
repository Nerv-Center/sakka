import { ref, computed } from 'vue'
import type { UserInfo } from '@/api/types'
import { UserInfo as UserInfoSchema } from '@/api/generated'
import { validateResponse } from '@/api/validate'
import { Value } from '@sinclair/typebox/value'
import { removeToken } from '@/utils/auth'

// Module-level singleton — shared across all components.
// Uses raw fetch() instead of request() to avoid circular dependency with
// router and to prevent infinite redirect loops (request() redirects to
// /login on 401, but useAuth is called from the login flow itself).
/** Who is signed in, as `currentUser` gives it. */
export type SignedInUser = { id: string; name: string; username: string }

/** Why the last `/api/auth/me` request did not say who is signed in. */
export type SignInCheckFailure =
  | { kind: 'server'; status: number; error: string | null }
  | { kind: 'unreadable' }
  | { kind: 'network' }

const user = ref<UserInfo | null>(null)
let loaded = false
const checkFailure = ref<SignInCheckFailure | null>(null)
/** The router opened the current page with no user because the sign-in check failed; App shows SignInCheckFailed in its place. */
const checkFailedOnPage = ref(false)
const logoutGuards = new Set<() => boolean | Promise<boolean>>()
const logoutHooks = new Set<() => void | Promise<void>>()

/** The `error` text of a JSON error body, or null when the body has none. */
async function errorText(res: Response): Promise<string | null> {
  const body: unknown = await res.json().catch(() => null)
  return body !== null && typeof body === 'object' && 'error' in body && typeof body.error === 'string' ? body.error : null
}

export function useAuth() {
  async function loadUser(): Promise<void> {
    let res: Response
    try {
      res = await fetch('/api/auth/me', {
        credentials: 'include',
      })
    } catch {
      // Transient network error — leave `loaded` false so the next
      // ensureLoaded() retries instead of permanently caching a null user,
      // which would bounce a valid session to /login until reload.
      user.value = null
      checkFailure.value = { kind: 'network' }
      return
    }
    if (res.status >= 500 || res.status === 429) {
      // The server could not answer now (a 503 while it cannot check the
      // session). That is not a sign-out: leave `loaded` false so the next
      // ensureLoaded() asks again, as after a network error.
      user.value = null
      checkFailure.value = { kind: 'server', status: res.status, error: await errorText(res) }
      return
    }
    try {
      if (res.ok) {
        const json: unknown = await res.json()
        try {
          // Shared contract policy: dev throws on drift, prod logs (deduped)
          // and returns the Cleaned payload. Accepting in prod matters here:
          // nulling a drifted 200 would lock out a stale cached bundle —
          // null user bounces to /login, login succeeds, /auth/me is still
          // "drifted", null again. A partially blank identity beats an
          // unusable session.
          user.value = validateResponse<UserInfo>(UserInfoSchema, json, '/api/auth/me')
        } catch {
          // Dev only (validateResponse throws only there): a 200 with the
          // wrong shape fails loudly to a definitive null rather than
          // rendering a blank identity. Cached below — a retry would hit
          // the same drift.
          user.value = null
        }
      } else {
        user.value = null
      }
    } catch {
      // A 200 whose body is not JSON (a proxy's HTML page): not an answer
      // either, so leave `loaded` false as above.
      user.value = null
      checkFailure.value = { kind: 'unreadable' }
      return
    }
    // Got a definitive answer (authenticated, 401 = logged out, or a
    // drifted 200): cache it so we don't refetch on every navigation.
    checkFailure.value = null
    loaded = true
  }

  /**
   * Asks the server who is signed in now, without changing the app-wide `user`: a page that
   * found its session ended checks whether the same person signed back in. Null when nobody
   * is signed in, the answer does not match the contract, or the request fails.
   */
  async function currentUserId(): Promise<string | null> {
    return (await currentUser())?.id ?? null
  }

  /** `currentUserId` with the name to show: the display name, or the username when there is none. */
  async function currentUser(): Promise<SignedInUser | null> {
    try {
      const res = await fetch('/api/auth/me', { credentials: 'include' })
      if (!res.ok) return null
      const json: unknown = await res.json()
      return Value.Check(UserInfoSchema, json) ? { id: String(json.id), name: json.display_name || json.username, username: json.username } : null
    } catch {
      return null
    }
  }

  async function ensureLoaded(): Promise<void> {
    if (!loaded) await loadUser()
  }

  function onBeforeLogout(guard: () => boolean | Promise<boolean>) {
    logoutGuards.add(guard)
    return () => { logoutGuards.delete(guard) }
  }

  /** Runs `hook` once every logout guard has allowed the logout, before the session ends. */
  function onLogout(hook: () => void | Promise<void>) {
    logoutHooks.add(hook)
    return () => { logoutHooks.delete(hook) }
  }

  async function logout(): Promise<void> {
    for (const guard of logoutGuards) {
      try { if (!await guard()) return } catch { return }
    }
    for (const hook of logoutHooks) {
      try { await hook() } catch (error) { console.error('A logout step failed', error) }
    }
    await fetch('/api/auth/logout', {
      method: 'POST',
      credentials: 'include',
    }).catch(() => {})
    // Unsaved post text kept in this browser must not stay readable after sign-out. Loaded on demand,
    // so the app's first page carries none of it.
    try {
      const { purgeRecoveryStorage } = await import('../editor/visual/recovery-purge')
      await purgeRecoveryStorage()
    } catch (error) {
      console.error('Could not clear unsaved post copies from this browser', error)
    }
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

  return { user, isAdmin, checkFailure, checkFailedOnPage, loadUser, currentUserId, currentUser, ensureLoaded, logout, onBeforeLogout, onLogout }
}
