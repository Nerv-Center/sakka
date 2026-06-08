import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

// useAuth keeps a module-level singleton (a `user` ref + a `loaded` flag).
// Reset the module between tests so each starts from a clean, unloaded state,
// and stub `fetch` per test.
beforeEach(() => {
  vi.resetModules()
})
afterEach(() => {
  vi.unstubAllGlobals()
})

function okUser(u: Record<string, unknown>) {
  return { ok: true, json: async () => u }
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
})
