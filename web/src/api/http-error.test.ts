import { afterEach, expect, it, vi } from 'vitest'
import { requestResponse } from './http-request'

vi.mock('../router', () => ({ router: { push: vi.fn(async () => {}), currentRoute: { value: { meta: {} } } } }))

afterEach(() => vi.unstubAllGlobals())
it('preserves a definitive authoring rejection code and status', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'Document changed', code: 'conflict' }), { status: 409 })))
  await expect(requestResponse('/post-documents/post', { method: 'PUT' })).rejects.toMatchObject({ message: 'Document changed', status: 409, code: 'conflict' })
})
it('keeps ordinary endpoint errors without inventing a code', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'Access denied' }), { status: 403 })))
  await expect(requestResponse('/admin/test')).rejects.toMatchObject({ message: 'Access denied', status: 403, code: undefined })
})
it('marks an ended session with status 401 and sends the user to sign in', async () => {
  const { router } = await import('../router')
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'Session is no longer valid. Sign in again.', code: 'credential_revoked' }), { status: 401 })))
  await expect(requestResponse('/post-documents/post', { method: 'PUT' })).rejects.toMatchObject({ message: 'Your session has ended. Sign in again.', status: 401 })
  await vi.waitFor(() => expect(router.push).toHaveBeenCalledWith('/login'))
})
