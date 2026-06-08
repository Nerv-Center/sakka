import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

// useAuth keeps a module-level singleton (a `user` ref + a `loaded` flag).
// Reset the module between tests so each starts from a clean, unloaded state,
// and stub `fetch` per test.
beforeEach(() => {
  vi.resetModules()
})
afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

// A complete UserInfo (the schema now validates /api/auth/me), with overrides.
function okUser(overrides: Record<string, unknown> = {}) {
  return {
    ok: true,
    json: async () => ({
      id: 1, username: 'x', role: 'user',
      display_name: null, default_bundle: null, public_contributions: false,
      ...overrides,
    }),
  }
}

describe('useAuth.ensureLoaded — resilience to a transient auth fetch failure', () => {
  it('retries after a network error instead of poisoning the session with a null user', async () => {
    const fetchMock = vi.fn()
      .mockRejectedValueOnce(new Error('network down'))                     // first attempt throws
      .mockResolvedValueOnce(okUser({ username: 'alice', role: 'admin' }))  // retry succeeds
    vi.stubGlobal('fetch', fetchMock)

    const { useAuth } = await import('./useAuth')
    const { user, ensureLoaded } = useAuth()

    // The first load throws. It must NOT be cached as "loaded", so the user
    // stays null but a subsequent ensureLoaded() is free to try again — a
    // transient blip on first paint shouldn't bounce a valid session to /login.
    await ensureLoaded()
    expect(user.value).toBeNull()

    // The next navigation (any ensureLoaded caller) retries and succeeds.
    await ensureLoaded()
    expect(fetchMock).toHaveBeenCalledTimes(2)
    expect(user.value).toMatchObject({ username: 'alice', role: 'admin' })
  })

  it('caches a definitive logged-out response (401) and does not refetch', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce({ ok: false, json: async () => ({}) })   // 401 = definitively logged out
      .mockResolvedValue(okUser({ username: 'bob', role: 'user' }))   // would succeed if it (wrongly) retried
    vi.stubGlobal('fetch', fetchMock)

    const { useAuth } = await import('./useAuth')
    const { user, ensureLoaded } = useAuth()

    await ensureLoaded()
    expect(user.value).toBeNull()

    // A definitive answer is cached — no refetch storm on every navigation.
    await ensureLoaded()
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(user.value).toBeNull()
  })

  it('treats a 200 with a drifted shape as no user — loudly, and without retrying', async () => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {})
    const fetchMock = vi.fn()
      // 200 OK but missing required UserInfo fields (username/role/...).
      .mockResolvedValueOnce({ ok: true, json: async () => ({ id: 1 }) })
      .mockResolvedValue(okUser({ username: 'late' }))
    vi.stubGlobal('fetch', fetchMock)

    const { useAuth } = await import('./useAuth')
    const { user, ensureLoaded } = useAuth()

    await ensureLoaded()
    expect(user.value).toBeNull()
    expect(errorSpy).toHaveBeenCalled() // failed loudly, not silently blank

    // Drift is definitive, not transient — don't retry-storm on every nav.
    await ensureLoaded()
    expect(fetchMock).toHaveBeenCalledTimes(1)
  })
})
