import { afterEach, expect, it, vi } from 'vitest'
import { requestResponse } from './http-request'
import { SignedOutError } from './http-error'
import { removeToken } from '@/utils/auth'

const routing = vi.hoisted(() => ({ meta: {} as Record<string, unknown> }))
vi.mock('../router', () => ({ router: { push: vi.fn(async () => {}), currentRoute: { get value() { return { meta: routing.meta } } } } }))
vi.mock('@/utils/auth', () => ({ removeToken: vi.fn() }))
afterEach(() => { routing.meta = {}; vi.unstubAllGlobals(); vi.clearAllMocks() })

async function signedOutSave() {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'Unauthorized' }), { status: 401 })))
  await expect(requestResponse('/post-documents/post', { method: 'PUT' })).rejects.toBeInstanceOf(SignedOutError)
  expect(removeToken).toHaveBeenCalledTimes(1)
  // The navigation is started from a lazily imported router; let it run.
  await vi.dynamicImportSettled()
  await new Promise(resolve => setTimeout(resolve, 0))
  return (await import('../router')).router
}

it('sends the user to sign in after a 401 on a route without keepPageWhenSignedOut', async () => {
  const router = await signedOutSave()
  expect(router.push).toHaveBeenCalledExactlyOnceWith('/login')
})

it('keeps the page open after a 401 on a route with keepPageWhenSignedOut', async () => {
  routing.meta = { keepPageWhenSignedOut: true }
  const router = await signedOutSave()
  expect(router.push).not.toHaveBeenCalled()
})
