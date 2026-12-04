import { afterEach, expect, it, vi } from 'vitest'
import { listAdminMedia, listMediaBackends } from './media'

afterEach(() => vi.unstubAllGlobals())

it('listAdminMedia sends the post filter', async () => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify([])))
  vi.stubGlobal('fetch', fetch)
  await listAdminMedia(undefined, undefined, { post: 'news/general/entry' })
  const url = fetch.mock.calls[0]![0]
  expect(url).toContain('limit=500')
  expect(url).toContain('post=news%2Fgeneral%2Fentry')
})

it('listMediaBackends returns the default backend with the names', async () => {
  const body = { default_backend: 'local', backends: ['bunny', 'local'] }
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify(body))))
  await expect(listMediaBackends()).resolves.toEqual(body)
})

it('listMediaBackends rejects the old array body', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify(['local']))))
  await expect(listMediaBackends()).rejects.toThrow()
})
