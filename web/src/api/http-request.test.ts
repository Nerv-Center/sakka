import { afterEach, expect, it, vi } from 'vitest'
import { expectSignedInUser, keepPageOpenWhenSignedOut, requestResponse } from './http-request'
import { SignedOutError } from './http-error'
import { removeToken } from '@/utils/auth'

const routing = vi.hoisted(() => ({ meta: {} as Record<string, unknown> }))
vi.mock('../router', () => ({ router: { push: vi.fn(async () => {}), currentRoute: { get value() { return { meta: routing.meta } } } } }))
vi.mock('@/utils/auth', () => ({ removeToken: vi.fn() }))
afterEach(() => { routing.meta = {}; vi.unstubAllGlobals(); vi.clearAllMocks() })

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
