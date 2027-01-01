import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'

const purge = vi.hoisted(() => ({ run: vi.fn<() => Promise<void>>() }))
const router = vi.hoisted(() => ({ push: vi.fn() }))
vi.mock('../editor/visual/recovery-purge', () => ({ purgeRecoveryStorage: () => purge.run() }))
vi.mock('../router', () => ({ router }))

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
  purge.run.mockReset().mockResolvedValue(undefined)
  router.push.mockReset()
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
  it.each([
    ['the server cannot answer', () => new Response('{"error":"Busy"}', { status: 503 })],
    ['the answer cannot be read', () => new Response('<html>', { status: 200 })],
    ['the network fails', () => { throw new TypeError('Failed to fetch') }],
  ])('asks again after signing in when %s, although it knew before that nobody was signed in', async (_name, failure) => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(new Response('{"error":"Unauthorized"}', { status: 401 }))
      .mockImplementationOnce(async () => failure())
      .mockResolvedValueOnce(okUser())
    vi.stubGlobal('fetch', fetchMock)
    const { user, ensureLoaded, loadUser } = (await import('./useAuth')).useAuth()
    await ensureLoaded()
    await loadUser()
    expect(user.value).toBeNull()
    await ensureLoaded()
    expect(user.value?.id).toBe(1)
    expect(fetchMock).toHaveBeenCalledTimes(3)
  })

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

  it.for([503, 500, 429])('retries after a %i from a server that could not answer', async (status, { signal }) => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce({ ok: false, status, json: async () => ({ error: 'credential check unavailable' }) })
      .mockResolvedValueOnce(okUser({ username: 'carol', role: 'user' }))
    vi.stubGlobal('fetch', fetchMock)

    const { useAuth } = await importUseAuth(signal)
    const { user, ensureLoaded } = useAuth()

    await ensureLoaded()
    expect(user.value).toBeNull()

    await ensureLoaded()
    expect(fetchMock).toHaveBeenCalledTimes(2)
    expect(user.value).toMatchObject({ username: 'carol' })
  })

  it('caches a definitive logged-out response (401) and does not refetch', async ({ signal }) => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce({ ok: false, status: 401, json: async () => ({}) })   // 401 = definitively logged out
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

describe('useAuth.checkFailure — why the sign-in check gave no answer', () => {
  async function failureAfter(answer: () => Promise<unknown>, signal: AbortSignal) {
    vi.stubGlobal('fetch', vi.fn(answer))
    const { useAuth } = await importUseAuth(signal)
    const { checkFailure, ensureLoaded } = useAuth()
    await ensureLoaded()
    return checkFailure.value
  }

  it('keeps the status and error text of a server error', async ({ signal }) => {
    const answer = async () => ({ ok: false, status: 503, json: async () => ({ error: 'credential check unavailable' }) })
    expect(await failureAfter(answer, signal)).toEqual({ kind: 'server', status: 503, error: 'credential check unavailable' })
  })

  it('keeps the status of a server error whose body has no error text', async ({ signal }) => {
    const answer = async () => ({ ok: false, status: 502, json: async () => { throw new SyntaxError('Unexpected token <') } })
    expect(await failureAfter(answer, signal)).toEqual({ kind: 'server', status: 502, error: null })
  })

  it('records a request that got no answer', async ({ signal }) => {
    const answer = async () => { throw new TypeError('Failed to fetch') }
    expect(await failureAfter(answer, signal)).toEqual({ kind: 'network' })
  })

  it('records a 200 whose body is not JSON', async ({ signal }) => {
    const answer = async () => ({ ok: true, status: 200, json: async () => { throw new SyntaxError('Unexpected token <') } })
    expect(await failureAfter(answer, signal)).toEqual({ kind: 'unreadable' })
  })

  it('clears the failure once the server answers', async ({ signal }) => {
    vi.stubGlobal('fetch', vi.fn()
      .mockResolvedValueOnce({ ok: false, status: 503, json: async () => ({ error: 'credential check unavailable' }) })
      .mockResolvedValueOnce({ ok: false, status: 401, json: async () => ({}) }))
    const { useAuth } = await importUseAuth(signal)
    const { user, checkFailure, ensureLoaded } = useAuth()

    await ensureLoaded()
    expect(checkFailure.value).not.toBeNull()
    await ensureLoaded()
    expect(checkFailure.value).toBeNull()
    expect(user.value).toBeNull()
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

describe('useAuth.logout — browser copies of unsaved posts', () => {
  /** Signs in, then records the order of the guard, the logout request, the purge and the logout event. */
  async function signedIn(allow: boolean) {
    const steps: string[] = []
    const fetchMock = vi.fn(async (url: string) => { if (url === '/api/auth/logout') steps.push('request'); return okUser({ username: 'alice' }) })
    vi.stubGlobal('fetch', fetchMock)
    purge.run.mockImplementation(async () => { steps.push('purge') })
    const onLogout = () => { steps.push('event') }
    window.addEventListener('sakka:logout', onLogout)
    const { useAuth } = await import('./useAuth')
    const auth = useAuth()
    await auth.loadUser()
    const release = auth.onBeforeLogout(async () => { steps.push('guard'); return allow })
    const releaseHook = auth.onLogout(async () => { steps.push('hook') })
    return { auth, steps, done: () => { release(); releaseHook(); window.removeEventListener('sakka:logout', onLogout) } }
  }

  it('clears browser copies after the guards allow logout', async () => {
    const { auth, steps, done } = await signedIn(true)
    await auth.logout()
    await vi.waitFor(() => expect(router.push).toHaveBeenCalledWith('/login'))
    expect(steps).toEqual(['guard', 'hook', 'request', 'purge', 'event'])
    expect(auth.user.value).toBeNull()
    done()
  })

  it('a guard that refuses keeps the browser copies', async () => {
    const { auth, steps, done } = await signedIn(false)
    await auth.logout()
    expect(steps).toEqual(['guard'])
    expect(purge.run).not.toHaveBeenCalled()
    expect(auth.user.value?.username).toBe('alice')
    done()
  })

  it('a guard that refuses after another allowed runs no logout hook', async () => {
    const { auth, steps, done } = await signedIn(true)
    const release = auth.onBeforeLogout(async () => { steps.push('refused'); return false })
    await auth.logout()
    expect(steps).toEqual(['guard', 'refused'])
    expect(purge.run).not.toHaveBeenCalled()
    release(); done()
  })

  it('a logout hook that fails does not block logout', async () => {
    const { auth, steps, done } = await signedIn(true)
    const failure = new Error('Editor closed')
    const release = auth.onLogout(() => { throw failure })
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    await auth.logout()
    await vi.waitFor(() => expect(router.push).toHaveBeenCalledWith('/login'))
    expect(steps).toEqual(['guard', 'hook', 'request', 'purge', 'event'])
    expect(logged).toHaveBeenCalledWith(expect.any(String), failure)
    release(); done()
  })

  it('a failing purge does not block logout', async () => {
    const { auth, steps, done } = await signedIn(true)
    const failure = new Error('Storage is unavailable')
    purge.run.mockImplementation(async () => { steps.push('purge'); throw failure })
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    await auth.logout()
    await vi.waitFor(() => expect(router.push).toHaveBeenCalledWith('/login'))
    expect(steps).toEqual(['guard', 'hook', 'request', 'purge', 'event'])
    expect(logged).toHaveBeenCalledWith(expect.any(String), failure)
    expect(auth.user.value).toBeNull()
    done()
  })
})

describe('useAuth.currentUserId — who is signed in, without changing the app-wide user', () => {
  it('gives the signed-in id as a string on a valid 200 and leaves the user unchanged', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(okUser({ id: 7, username: 'alice' }))
      .mockResolvedValueOnce({ ok: true, status: 200, json: async () => ({ id: 8, username: 'bob', role: 'user', display_name: null, default_bundle: null, public_contributions: false }) })
    vi.stubGlobal('fetch', fetchMock)
    const { useAuth } = await import('./useAuth')
    const auth = useAuth()
    await auth.loadUser()
    expect(await auth.currentUserId()).toBe('8')
    expect(fetchMock).toHaveBeenLastCalledWith('/api/auth/me', { credentials: 'include' })
    expect(auth.user.value).toMatchObject({ id: 7, username: 'alice' })
  })

  it('gives null on a 401, a drifted 200 or a network error, and leaves the user unchanged', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(okUser({ id: 7, username: 'alice' }))
      .mockResolvedValueOnce({ ok: false, status: 401, json: async () => ({ error: 'Unauthorized' }) })
      .mockResolvedValueOnce({ ok: true, status: 200, json: async () => ({ id: 7, username: 'alice' }) })
      .mockRejectedValueOnce(new Error('network down'))
    vi.stubGlobal('fetch', fetchMock)
    const { useAuth } = await import('./useAuth')
    const auth = useAuth()
    await auth.loadUser()
    expect(await auth.currentUserId()).toBeNull()
    expect(await auth.currentUserId()).toBeNull()
    expect(await auth.currentUserId()).toBeNull()
    expect(auth.user.value).toMatchObject({ id: 7, username: 'alice' })
  })
})

describe('useAuth.currentUser — who is signed in, with the name to show', () => {
  it('gives the id as a string, the display name and the username, and leaves the user unchanged', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce(okUser({ id: 7, username: 'alice' }))
      .mockResolvedValueOnce({ ok: true, status: 200, json: async () => ({ id: 8, username: 'jberg', role: 'user', display_name: 'Jonas Berg', default_bundle: null, public_contributions: false }) })
      .mockResolvedValueOnce({ ok: true, status: 200, json: async () => ({ id: 9, username: 'kim', role: 'user', display_name: null, default_bundle: null, public_contributions: false }) })
    vi.stubGlobal('fetch', fetchMock)
    const { useAuth } = await import('./useAuth')
    const auth = useAuth()
    await auth.loadUser()
    expect(await auth.currentUser()).toEqual({ id: '8', name: 'Jonas Berg', username: 'jberg' })
    // A user with no display name is shown by username.
    expect(await auth.currentUser()).toEqual({ id: '9', name: 'kim', username: 'kim' })
    expect(auth.user.value).toMatchObject({ id: 7, username: 'alice' })
  })

  it('gives null on a 401, a drifted 200 or a network error', async () => {
    const fetchMock = vi.fn()
      .mockResolvedValueOnce({ ok: false, status: 401, json: async () => ({ error: 'Unauthorized' }) })
      .mockResolvedValueOnce({ ok: true, status: 200, json: async () => ({ id: 7, username: 'alice' }) })
      .mockRejectedValueOnce(new Error('network down'))
    vi.stubGlobal('fetch', fetchMock)
    const { useAuth } = await import('./useAuth')
    const auth = useAuth()
    expect(await auth.currentUser()).toBeNull()
    expect(await auth.currentUser()).toBeNull()
    expect(await auth.currentUser()).toBeNull()
  })
})
