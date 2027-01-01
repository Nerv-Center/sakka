import { afterEach, describe, expect, it, vi } from 'vitest'
import { apiFetch, expectSignedInUser, keepPageOpenWhenSignedOut, nameAppUser, onUserChanged, requestResponse } from './http-request'
import { SignedOutError, UserChangedError } from './http-error'
import { removeToken } from '@/utils/auth'

const routing = vi.hoisted(() => ({ meta: {} as Record<string, unknown> }))
vi.mock('../router', () => ({ router: { push: vi.fn(async () => {}), currentRoute: { get value() { return { meta: routing.meta } } } } }))
vi.mock('@/utils/auth', () => ({ removeToken: vi.fn() }))
afterEach(() => { routing.meta = {}; nameAppUser(null); vi.unstubAllGlobals(); vi.clearAllMocks() })

async function signedOutSave() {
  vi.clearAllMocks()
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'Unauthorized' }), { status: 401 })))
  await expect(requestResponse('/post-documents/post', { method: 'PUT' })).rejects.toBeInstanceOf(SignedOutError)
  expect(removeToken).toHaveBeenCalledTimes(1)
  // The navigation is started from a lazily imported router; let it run.
  await vi.dynamicImportSettled()
  await new Promise(resolve => setTimeout(resolve, 0))
  return (await import('../router')).router
}

it('sends the user to sign in after a 401 when no page keeps itself open', async () => {
  const router = await signedOutSave()
  expect(router.push).toHaveBeenCalledExactlyOnceWith('/login')
})

it('sends the user to sign in after a 401 on a route whose meta used to keep it open', async () => {
  routing.meta = { keepPageWhenSignedOut: true }
  const router = await signedOutSave()
  expect(router.push).toHaveBeenCalledExactlyOnceWith('/login')
})

it('keeps the page open after a 401 while a page keeps itself open, and only then', async () => {
  const release = keepPageOpenWhenSignedOut(), other = keepPageOpenWhenSignedOut()
  let router = await signedOutSave()
  expect(router.push).not.toHaveBeenCalled()
  release(); release()
  router = await signedOutSave()
  expect(router.push).not.toHaveBeenCalled()
  other()
  router = await signedOutSave()
  expect(router.push).toHaveBeenCalledExactlyOnceWith('/login')
})

it('tells another user signed in apart from an ended session on a 401', async () => {
  const release = keepPageOpenWhenSignedOut()
  try {
    const answer = (body: string) => { vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(body, { status: 401 }))); return requestResponse('/post-documents/post', { method: 'PUT' }) }
    const changed = await answer(JSON.stringify({ error: 'A different user is signed in.', code: 'user_changed' })).catch((error: unknown) => error)
    expect(changed).toBeInstanceOf(UserChangedError)
    expect(changed).toBeInstanceOf(SignedOutError)
    for (const body of [JSON.stringify({ error: 'Unauthorized' }), JSON.stringify({ error: 'Unauthorized', code: 'session_expired' }), 'not json', '']) {
      const ended = await answer(body).catch((error: unknown) => error)
      expect(ended).toBeInstanceOf(SignedOutError)
      expect(ended).not.toBeInstanceOf(UserChangedError)
    }
    expect(removeToken).toHaveBeenCalledTimes(5)
  } finally { release() }
})

it('names the expected user on every request while a page registers one, the latest of two, and none after the release', async () => {
  const fetch = vi.fn(async (_path: string, _init: RequestInit) => new Response('{}', { status: 200 }))
  vi.stubGlobal('fetch', fetch)
  const named = async () => {
    await requestResponse('/post-documents/post', { method: 'PUT', headers: { 'Content-Type': 'application/json' } })
    return new Headers(fetch.mock.calls.at(-1)![1].headers).get('X-Sakka-Expected-User')
  }
  expect(await named()).toBeNull()
  const release = expectSignedInUser('7')
  expect(await named()).toBe('7')
  const other = expectSignedInUser('9')
  expect(await named()).toBe('9')
  other(); other()
  expect(await named()).toBe('7')
  release()
  expect(await named()).toBeNull()
})

it("names the app's user when no page registers one, and the page's user when one does", async () => {
  const fetch = vi.fn(async (_path: string, _init: RequestInit) => new Response('{}', { status: 200 }))
  vi.stubGlobal('fetch', fetch)
  const named = async (send: () => Promise<Response>) => {
    await send()
    return new Headers(fetch.mock.calls.at(-1)![1].headers).get('X-Sakka-Expected-User')
  }
  const form = new FormData()
  nameAppUser('3')
  expect(await named(() => requestResponse('/settings', { method: 'PUT' }))).toBe('3')
  expect(await named(() => apiFetch('/media', { method: 'POST', body: form }))).toBe('3')
  expect(fetch.mock.calls.at(-1)![1]).toMatchObject({ method: 'POST', credentials: 'include', body: form })
  const release = expectSignedInUser('7')
  expect(await named(() => apiFetch('/profile'))).toBe('7')
  release()
  expect(await named(() => apiFetch('/profile'))).toBe('3')
  nameAppUser(null)
  expect(await named(() => apiFetch('/profile'))).toBeNull()
})

describe('an answer that says another user is signed in', () => {
  const changed = () => new Response(JSON.stringify({ error: 'A different user is signed in.', code: 'user_changed' }), { status: 401 })
  async function pushed() {
    await vi.dynamicImportSettled()
    await new Promise(resolve => setTimeout(resolve, 0))
    return vi.mocked((await import('../router')).router.push).mock.calls.length
  }

  it('goes to the app with the method, and no sign-in page opens', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => changed()))
    const methods: string[] = [], stop = onUserChanged(method => methods.push(method))
    try {
      await expect(requestResponse('/spaces')).rejects.toBeInstanceOf(UserChangedError)
      await expect(requestResponse('/settings', { method: 'PUT' })).rejects.toBeInstanceOf(UserChangedError)
      await expect(apiFetch('/themes/import', { method: 'POST' })).rejects.toBeInstanceOf(UserChangedError)
      expect(methods).toEqual(['GET', 'PUT', 'POST'])
      expect(await pushed()).toBe(0)
    } finally { stop() }
  })

  it.each([
    ['a load', '/spaces', undefined, 'Not loaded. Another user was signed in.'],
    ['a preview', '/posts/preview', 'POST', 'Not loaded. Another user was signed in.'],
    ['a save', '/settings', 'PUT', 'Not saved. Another user was signed in.'],
    ['a save of a note named preview', '/spaces/notes/general/posts/site-preview', 'PUT', 'Not saved. Another user was signed in.'],
    ['a new entry', '/spaces', 'POST', 'Not saved. Another user was signed in.'],
  ])('names what failed for %s, in words that stay true once the user is back', async (_name, path, method, message) => {
    vi.stubGlobal('fetch', vi.fn(async () => changed()))
    const stop = onUserChanged(() => {})
    try { await expect(requestResponse(path, { method })).rejects.toThrow(message) } finally { stop() }
  })

  it('stays with a page that registers its own user', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => changed()))
    const told = vi.fn(), stop = onUserChanged(told), page = expectSignedInUser('7'), keep = keepPageOpenWhenSignedOut()
    try {
      await expect(requestResponse('/post-documents/post', { method: 'PUT' })).rejects.toBeInstanceOf(UserChangedError)
      expect(told).not.toHaveBeenCalled()
      expect(await pushed()).toBe(0)
    } finally { stop(); page(); keep() }
  })

  it('opens the sign-in page when nothing handles it', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => changed()))
    onUserChanged(() => {})()
    await expect(requestResponse('/spaces')).rejects.toBeInstanceOf(UserChangedError)
    expect(await pushed()).toBe(1)
  })
})

it('apiFetch gives every other answer to its caller, an ended session included', async () => {
  const told = vi.fn(), stop = onUserChanged(told)
  try {
    for (const [status, body] of [[401, '{"error":"Unauthorized"}'], [401, 'not json'], [404, '{"error":"Not found"}'], [200, '{}']] as const) {
      vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(body, { status })))
      const res = await apiFetch('/profile')
      expect(res.status).toBe(status)
      expect(await res.text()).toBe(body)
    }
    expect(told).not.toHaveBeenCalled()
    expect((await import('../router')).router.push).not.toHaveBeenCalled()
  } finally { stop() }
})
