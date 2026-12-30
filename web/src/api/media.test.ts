import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { afterEach, expect, it, vi } from 'vitest'
import { listAdminMedia, listMediaBackends, listSpaceMediaByName, migrateMedia, setDefaultUploadBackend, uploadMedia } from './media'
import { HttpError } from './http-error'
import { MAX_MEDIA_FILE_BYTES } from './media-upload'
import { filesForTwoRequests, filesOf, refuseSecondUpload } from './media-upload.test-support'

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
  const body = { default_backend: 'local', backends: ['bunny', 'local'], s3_backends: ['bunny'], upload_backend: 'bunny', private_upload_backend: null }
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify(body))))
  await expect(listMediaBackends()).resolves.toEqual(body)
})

it('listMediaBackends rejects the old array body', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify(['local']))))
  await expect(listMediaBackends()).rejects.toThrow()
})

it('migrateMedia returns the files and reasons when no file was moved', async () => {
  const failed = [
    { filename: 'a.mov', error: 'The file could not be read. The reason is in the server log.', status: 500 },
    { filename: 'b.mov', error: 'Not tried. The storage stopped answering.', status: 500 },
  ]
  const body = { error: '2 files could not be migrated: The file could not be read. The reason is in the server log.', migrated: 0, skipped: 0, failed }
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify(body), { status: 500 })))
  await expect(migrateMedia('cold', 'local')).resolves.toEqual({ migrated: 0, skipped: 0, failed })
})

it('migrateMedia fails with the message of a refusal without files', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'Admin access required' }), { status: 403 })))
  await expect(migrateMedia('cold', 'local')).rejects.toMatchObject({ message: 'Admin access required', status: 403 })
})

it('setDefaultUploadBackend puts the selected name and returns the media config', async () => {
  const body = {
    default_backend: 'local',
    selected_upload_backend: 'archive',
    upload_default: 'archive',
    private_upload_default: 'archive',
    private_upload_default_with_s3: 'archive',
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
  expect(fetch).toHaveBeenCalledWith('/api/media/config', expect.objectContaining({
    method: 'PATCH',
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

it.each([
  [undefined, 'local', ['space', 'expected_default', 'files']],
  ['archive', undefined, ['space', 'backend', 'files']],
  [undefined, undefined, ['space', 'files']],
] as const)('places upload destination fields before files for backend %s and expected default %s', async (backend, expectedDefault, keys) => {
  const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify([])))
  vi.stubGlobal('fetch', fetch)
  const files = [new File(['a'], 'file.txt')] as unknown as FileList
  await uploadMedia(files, 'news', backend, expectedDefault)
  const body: FormData = fetch.mock.calls[0]![1].body
  expect([...body.keys()]).toEqual(keys)
  expect(body.get('backend')).toBe(backend ?? null)
  expect(body.get('expected_default')).toBe(expectedDefault ?? null)
})

it('uploadMedia sends nothing when a file is larger than the server stores', async () => {
  const fetch = vi.fn()
  vi.stubGlobal('fetch', fetch)
  await expect(uploadMedia(filesOf({ 'a.mov': 10, 'b.mov': MAX_MEDIA_FILE_BYTES + 1 })))
    .rejects.toMatchObject({ message: "File 'b.mov' exceeds maximum size of 50 MB", status: 413 })
  expect(fetch).not.toHaveBeenCalled()
})

it('uploadMedia sends files that are too large together in several requests', async () => {
  const entry = (name: string) => ({ name, url: `/media/${name}`, size: 1 })
  const fetch = vi.fn().mockImplementation(async (_url: string, init: { body: FormData }) =>
    new Response(JSON.stringify(init.body.getAll('files').map(file => entry((file as File).name)))))
  vi.stubGlobal('fetch', fetch)
  const half = MAX_MEDIA_FILE_BYTES / 2
  const files = filesOf({ 'a.mov': MAX_MEDIA_FILE_BYTES, 'b.mov': half, 'c.mov': half, 'd.mov': 1 })
  const entries = await uploadMedia(files, 'news', 'archive')
  const sent = fetch.mock.calls.map(call => call[1].body as FormData)
  expect(sent.map(body => body.getAll('files').map(file => (file as File).name)))
    .toEqual([['a.mov'], ['b.mov', 'c.mov'], ['d.mov']])
  expect(sent.map(body => [body.get('space'), body.get('backend')])).toEqual(Array(3).fill(['news', 'archive']))
  expect(entries.map(({ name }) => name)).toEqual(['a.mov', 'b.mov', 'c.mov', 'd.mov'])
})

it('uploadMedia preserves uncertainty when the first multi-file request fails', async () => {
  const fetch = vi.fn().mockResolvedValueOnce(
    new Response(JSON.stringify({ error: 'Refused' }), { status: 400 }),
  )
  vi.stubGlobal('fetch', fetch)
  const half = MAX_MEDIA_FILE_BYTES / 2
  const files = filesOf({ 'a.mov': half, 'b.mov': half, 'c.mov': 1 })
  const attempt = uploadMedia(files)
  await expect(attempt).rejects.toBeInstanceOf(HttpError)
  await expect(attempt).rejects.toMatchObject({ status: 400, message: 'Refused' })
  await expect(attempt).rejects.not.toHaveProperty('entries')
  expect(fetch).toHaveBeenCalledTimes(1)
  const body: FormData = fetch.mock.calls[0]![1].body
  expect(body.getAll('files').map(file => (file as File).name)).toEqual(['a.mov', 'b.mov'])
})

it('uploadMedia gives the stored files with the error of a later request', async () => {
  const stored = { name: 'first.png', url: '/media/first.png', size: 1 }
  const fetch = refuseSecondUpload([stored], 'The upload default changed.', 409)
  await expect(uploadMedia(filesForTwoRequests())).rejects.toMatchObject({
    message: 'At least 1 of 3 files uploaded. The upload default changed.',
    entries: [stored],
    cause: expect.objectContaining({ message: 'The upload default changed.', status: 409 }),
  })
  expect(fetch).toHaveBeenCalledTimes(2)
})

it('uploadMedia gives the stored files when the connection fails later', async () => {
  const stored = { name: 'first.png', url: '/media/first.png', size: 1 }
  vi.stubGlobal('fetch', vi.fn()
    .mockResolvedValueOnce(new Response(JSON.stringify([stored])))
    .mockRejectedValueOnce(new TypeError('Failed to fetch')))
  await expect(uploadMedia(filesForTwoRequests()))
    .rejects.toMatchObject({ message: 'At least 1 of 3 files uploaded. Failed to fetch', entries: [stored] })
})

it('knows the largest file the server stores', () => {
  const source = readFileSync(resolve(import.meta.dirname, '../../../engine/src/api/media/validation.rs'), 'utf8')
  const megabytes = /MAX_FILE_SIZE: usize = (\d+) \* 1024 \* 1024;/.exec(source)?.[1]
  expect(MAX_MEDIA_FILE_BYTES).toBe(Number(megabytes) * 1024 * 1024)
})

it('preserves the message and HTTP status of an upload conflict', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue(new Response(JSON.stringify({ error: 'The upload default changed.' }), { status: 409 })))
  const files = [new File(['a'], 'file.txt')] as unknown as FileList
  const result = uploadMedia(files)
  await expect(result).rejects.toBeInstanceOf(HttpError)
  await expect(result).rejects.toMatchObject({ message: 'The upload default changed.', status: 409 })
})

it('listSpaceMediaByName sends the names joined by line breaks', async () => {
  const body = [{ filename: 'news/a b.png', url: '/media/news/a b.png', size: 12, content_type: 'image/png', is_private: false }]
  const fetch = vi.fn().mockImplementation(async () => new Response(JSON.stringify(body)))
  vi.stubGlobal('fetch', fetch)
  await expect(listSpaceMediaByName('news', ['news/a b.png', 'news/c.jpg'])).resolves.toEqual(body)
  const url = new URL(fetch.mock.calls[0]![0], 'http://x')
  expect(url.pathname.endsWith('/spaces/news/media')).toBe(true)
  expect(url.searchParams.get('names')).toBe('news/a b.png\nnews/c.jpg')
  expect(url.searchParams.has('q')).toBe(false)
})

it('uploadMedia says why the server ended a slow upload', async () => {
  const stalled = 'The upload stopped sending data. Try again.'
  const answers: [Response, string][] = [
    [new Response(JSON.stringify({ error: stalled }), { status: 400 }), stalled],
    [new Response(null, { status: 504 }), 'The upload took too long. Try again.'],
    [new Response(null, { status: 502 }), 'HTTP 502'],
  ]
  for (const [answer, message] of answers) {
    vi.stubGlobal('fetch', vi.fn().mockResolvedValue(answer))
    await expect(uploadMedia([] as unknown as FileList)).rejects.toThrow(message)
  }
})
