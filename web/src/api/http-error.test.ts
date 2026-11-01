import { afterEach, expect, it, vi } from 'vitest'
import { requestResponse } from './http-request'

afterEach(() => vi.unstubAllGlobals())
it('preserves a definitive authoring rejection code and status', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'Document changed', code: 'conflict' }), { status: 409 })))
  await expect(requestResponse('/post-documents/post', { method: 'PUT' })).rejects.toMatchObject({ message: 'Document changed', status: 409, code: 'conflict' })
})
it('keeps ordinary endpoint errors without inventing a code', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'Access denied' }), { status: 403 })))
  await expect(requestResponse('/admin/test')).rejects.toMatchObject({ message: 'Access denied', status: 403, code: undefined })
})
