import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

// useAuth keeps a module-level singleton (a `user` ref + a `loaded` flag).
// Reset the module between tests so each starts from a clean, unloaded state,
// and stub `fetch` per test.
//
// The first import of useAuth transforms its module graph, the generated API
// contracts among it, which takes seconds on a busy machine. Do it once while
// the file is collected, so it does not count against the 5 s timeout of the
// first test; the imports after vi.resetModules() only run the modules again.
await import('./useAuth')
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

// Vitest cannot stop a test that timed out: it keeps running, and once its
// import returns it would call fetch, which by then is the next test's stub.
// Vitest aborts the test's signal at the timeout, so stop there instead.
async function importUseAuth(signal: AbortSignal) {
  const mod = await import('./useAuth')
  signal.throwIfAborted()
  return mod
}

describe('useAuth.ensureLoaded — resilience to a transient auth fetch failure', () => {
  it('retries after a network error instead of poisoning the session with a null user', async ({ signal }) => {
    const fetchMock = vi.fn()
      .mockRejectedValueOnce(new Error('network down'))                     // first attempt throws
      .mockResolvedValueOnce(okUser({ username: 'alice', role: 'admin' }))  // retry succeeds
    vi.stubGlobal('fetch', fetchMock)

    const { useAuth } = await importUseAuth(signal)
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

  it('caches a definitive logged-out response (401) and does not refetch', async ({ signal }) => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce({ ok: false, json: async () => ({}) })   // 401 = definitively logged out
      .mockResolvedValue(okUser({ username: 'bob', role: 'user' }))   // would succeed if it (wrongly) retried
    vi.stubGlobal('fetch', fetchMock)

    const { useAuth } = await importUseAuth(signal)
    const { user, ensureLoaded } = useAuth()

    await ensureLoaded()
    expect(user.value).toBeNull()

    // A definitive answer is cached — no refetch storm on every navigation.
    await ensureLoaded()
    expect(fetchMock).toHaveBeenCalledTimes(1)
    expect(user.value).toBeNull()
  })

  it('treats a 200 with a drifted shape as no user — loudly, and without retrying', async ({ signal }) => {
    const errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {})
    const fetchMock = vi.fn()
      // 200 OK but missing required UserInfo fields (username/role/...).
      .mockResolvedValueOnce({ ok: true, json: async () => ({ id: 1 }) })
      .mockResolvedValue(okUser({ username: 'late' }))
    vi.stubGlobal('fetch', fetchMock)

    const { useAuth } = await importUseAuth(signal)
    const { user, ensureLoaded } = useAuth()

    await ensureLoaded()
    expect(user.value).toBeNull()
    expect(errorSpy).toHaveBeenCalled() // failed loudly, not silently blank

    // Drift is definitive, not transient — don't retry-storm on every nav.
    await ensureLoaded()
    expect(fetchMock).toHaveBeenCalledTimes(1)
  })
})

// loadUser routes /api/auth/me through the shared validateResponse policy
// (dev throws on drift, prod logs once and accepts). These tests drive
// contractMode directly instead of relying on vitest's default
// import.meta.env.DEV value, so the dev/prod split stays covered even if
// that default ever changes. A pure valid-payload load is already covered
// above (the retry-then-succeed case), so it isn't repeated here.
describe('useAuth.loadUser — shared contract policy for /api/auth/me', () => {
  // Fresh module graph per case: useAuth and validate must come from the
  // same import so mutating contractMode here is visible inside loadUser.
  async function freshUseAuth(signal: AbortSignal) {
    vi.resetModules()
    const mod = await importUseAuth(signal)
    const validate = await import('@/api/validate')
    signal.throwIfAborted()
    validate.resetContractLogDedupe()
    return { useAuth: mod.useAuth, contractMode: validate.contractMode }
  }

  // role is required and missing — fails Value.Check against UserInfo.
  const drifted = { id: 1, username: 'alice', display_name: null, public_contributions: false }

  function mockMe(payload: unknown) {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue({
      ok: true, status: 200, json: async () => payload,
    } as unknown as Response))
  }

  it('dev: a drifted /auth/me 200 yields a definitive null user', async ({ signal }) => {
    const { useAuth, contractMode } = await freshUseAuth(signal)
    contractMode.throwOnMismatch = true
    const spy = vi.spyOn(console, 'error').mockImplementation(() => {})
    mockMe(drifted)
    const { user, loadUser } = useAuth()
    await loadUser()
    expect(user.value).toBeNull()
    expect(spy).toHaveBeenCalled()
    spy.mockRestore()
  })

  it('prod: a drifted /auth/me 200 is accepted — no lockout loop', async ({ signal }) => {
    const { useAuth, contractMode } = await freshUseAuth(signal)
    contractMode.throwOnMismatch = false
    const spy = vi.spyOn(console, 'error').mockImplementation(() => {})
    mockMe({ ...drifted })
    const { user, loadUser } = useAuth()
    await loadUser()
    expect(user.value).not.toBeNull()
    expect(user.value?.username).toBe('alice')
    expect(spy).toHaveBeenCalledTimes(1)
    spy.mockRestore()
  })
})


it('keeps the account signed in when a pre-logout recovery guard fails', async ({ signal }) => {
  const fetchMock = vi.fn().mockResolvedValue(okUser({username:'alice'}))
  vi.stubGlobal('fetch', fetchMock)
  const { useAuth } = await importUseAuth(signal)
  const auth = useAuth()
  await auth.loadUser()
  const release = auth.onBeforeLogout(async () => false)
  await auth.logout()
  expect(fetchMock).toHaveBeenCalledTimes(1)
  expect(auth.user.value?.username).toBe('alice')
  release()
})
