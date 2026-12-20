import { afterEach, expect, it, vi } from 'vitest'
import { listAdminMedia, listMediaBackends, setDefaultUploadBackend } from './media'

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

it('setDefaultUploadBackend puts the selected name and returns the media config', async () => {
  const body = {
    default_backend: 'local',
    selected_upload_backend: 'archive',
    upload_default: 'archive',
    backends: [{
      name: 'archive',
      type: 'local',
      path_style: false,
      has_access_key: false,
      has_secret_key: false,
      loaded: true,
      upload_available: true,
    }],
    s3_available: false,
    restart_required: [],
  }
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify(body)))
  vi.stubGlobal('fetch', fetch)

  await expect(setDefaultUploadBackend('archive')).resolves.toEqual(body)
  expect(fetch).toHaveBeenCalledOnce()
  expect(fetch).toHaveBeenCalledWith('/api/media/config/default', expect.objectContaining({
    method: 'PUT',
    body: JSON.stringify({ name: 'archive' }),
  }))
})

it('setDefaultUploadBackend rejects a response missing the upload selection', async () => {
  const body = {
    default_backend: 'local',
    backends: [],
    s3_available: false,
    restart_required: [],
  }
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify(body))))

  await expect(setDefaultUploadBackend('archive')).rejects.toThrow()
})
