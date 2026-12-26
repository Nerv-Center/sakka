import { beforeEach, expect, it, vi } from 'vitest'
import { openGate } from './session-gate'
import { getUploadUsage, listSpaceMedia, listSpaceMediaByName } from '../../api/media'
import { NetworkError, uploadMediaFile } from '../../api/media-upload'
import { HttpError, SignedOutError, UserChangedError } from '../../api/http-error'
import { MediaUploadError } from '../../editor/visual/editor-host'
import { getMediaMetadata } from '../../api/media-metadata'
import { createPostMediaOperations, nextMediaName } from './media-operations'
import { deferred } from './test-fixtures'
import type { SpaceMediaEntry } from '../../api/types'

vi.mock('../../api/media', () => ({ listSpaceMedia: vi.fn(), listSpaceMediaByName: vi.fn(), getUploadUsage: vi.fn() }))
vi.mock('../../api/media-metadata', () => ({ getMediaMetadata: vi.fn() }))
vi.mock('../../api/media-upload', async original => ({ ...await original<typeof import('../../api/media-upload')>(), uploadMediaFile: vi.fn() }))
const list = vi.mocked(listSpaceMedia)
const byName = vi.mocked(listSpaceMediaByName)
const upload = vi.mocked(uploadMediaFile)
const entry = (filename: string, content_type: string, size = 10): SpaceMediaEntry => ({ filename, url: `/media/${filename}`, size, content_type, is_private: false })
const entries = [entry('blog/cat.jpg', 'image/jpeg', 11), entry('blog/clip.mp4', 'video/mp4', 22), entry('blog/old.MOV', 'application/octet-stream', 33), entry('blog/notes.pdf', 'application/pdf')]
beforeEach(() => {
  list.mockReset(); list.mockResolvedValue(entries)
  byName.mockReset(); byName.mockResolvedValue([])
  upload.mockReset(); upload.mockImplementation(async ({ name }) => ({ name: `blog/${name}`, size: 3, url: `/media/blog/${name}` }))
})
const operations = (namePrefix = 'my-trip') => createPostMediaOperations({ gate: openGate, space: 'blog', namePrefix: () => namePrefix })
const picture = (name = 'image.png', type = 'image/png', size = 3) => { const file = new File([new Uint8Array(3)], name, { type }); if (size !== 3) Object.defineProperty(file, 'size', { value: size }); return file }
const failure = async (promise: Promise<unknown>) => { const error = await promise.catch((cause: unknown) => cause); expect(error).toBeInstanceOf(MediaUploadError); return error as MediaUploadError }

it('resolves library names, https links, not http links', async () => {
  const media = operations()
  expect(await media.resolve('blog/cat.jpg')).toBe('/media/blog/cat.jpg')
  expect(await media.resolve('blog/clip.mp4')).toBe('/media/blog/clip.mp4')
  expect(await media.resolve('https://example.com/a.png')).toBe('https://example.com/a.png')
  await expect(media.resolve('http://x/a.png')).rejects.toThrow()
  expect(await media.resolve('cat.jpg')).toBeUndefined()
  expect(await media.resolve('old-cat.jpg')).toBeUndefined()
  expect(media.videoTitle).toBeUndefined()
})

it('lists only images or only videos', async () => {
  const media = operations()
  expect(await media.list('image')).toEqual([{ name: 'blog/cat.jpg', url: '/media/blog/cat.jpg', size: 11, kind: 'image' }])
  expect(await media.list('video')).toEqual([
    { name: 'blog/clip.mp4', url: '/media/blog/clip.mp4', size: 22, kind: 'video' },
    { name: 'blog/old.MOV', url: '/media/blog/old.MOV', size: 33, kind: 'video' },
  ])
})

it('loads the space list once', async () => {
  const wait = deferred<SpaceMediaEntry[]>()
  list.mockReturnValueOnce(wait.promise)
  const media = operations()
  const pending = Promise.all([media.list('image'), media.list('video'), media.resolve('blog/cat.jpg')])
  wait.resolve(entries)
  await pending
  await media.resolve('blog/clip.mp4')
  expect(list).toHaveBeenCalledTimes(1)
  expect(list).toHaveBeenCalledWith('blog')

  // A failed load is not kept: the next call asks again.
  const failing = operations()
  list.mockRejectedValueOnce(new Error('offline'))
  await expect(failing.resolve('blog/cat.jpg')).rejects.toThrow('offline')
  expect(await failing.resolve('blog/cat.jpg')).toBe('/media/blog/cat.jpg')

  // An aborted call stops waiting without cancelling the shared load.
  const shared = deferred<SpaceMediaEntry[]>()
  list.mockReturnValueOnce(shared.promise)
  const third = operations(), controller = new AbortController()
  const aborted = third.resolve('blog/cat.jpg', controller.signal), kept = third.resolve('blog/cat.jpg')
  controller.abort()
  await expect(aborted).rejects.toMatchObject({ name: 'AbortError' })
  shared.resolve(entries)
  expect(await kept).toBe('/media/blog/cat.jpg')
})

/** A listing of 500 files out of 501 in the space: the newest ones only. */
const cutShort = () => Array.from({ length: 500 }, (_, index) => entry(`blog/${index}.jpg`, 'image/jpeg'))
const tick = () => new Promise(resolve => setTimeout(resolve, 0))

it('looks a name past the newest 500 files up by name', async () => {
  list.mockResolvedValueOnce(cutShort())
  byName.mockResolvedValueOnce([entry('blog/old.jpg', 'image/jpeg')])
  const media = operations()
  expect(await media.resolve('blog/old.jpg')).toBe('/media/blog/old.jpg')
  expect(byName).toHaveBeenCalledTimes(1)
  expect(byName).toHaveBeenCalledWith('blog', ['blog/old.jpg'])
  const picker = await media.list('image')
  expect(picker).toHaveLength(500)
  expect(picker.some(item => item.name === 'blog/old.jpg')).toBe(false)
})

it('shares one lookup between names resolved together', async () => {
  list.mockResolvedValueOnce(cutShort())
  byName.mockResolvedValueOnce([entry('blog/a.jpg', 'image/jpeg'), entry('blog/c.jpg', 'image/jpeg')])
  const media = operations()
  const results = await Promise.all([media.resolve('blog/a.jpg'), media.resolve('blog/b.jpg'), media.resolve('blog/c.jpg'), media.resolve('blog/a.jpg')])
  expect(results).toEqual(['/media/blog/a.jpg', undefined, '/media/blog/c.jpg', '/media/blog/a.jpg'])
  expect(byName).toHaveBeenCalledTimes(1)
  expect(byName).toHaveBeenCalledWith('blog', ['blog/a.jpg', 'blog/b.jpg', 'blog/c.jpg'])
})

it('remembers a name the lookup did not return', async () => {
  list.mockResolvedValueOnce(cutShort())
  const media = operations()
  expect(await media.resolve('blog/gone.jpg')).toBeUndefined()
  expect(await media.resolve('blog/gone.jpg')).toBeUndefined()
  expect(byName).toHaveBeenCalledTimes(1)
})

it('sends at most 100 names in a request', async () => {
  list.mockResolvedValueOnce(cutShort())
  const names = Array.from({ length: 150 }, (_, index) => `blog/old-${index}.jpg`)
  byName.mockImplementation(async (_space, requested) => requested.map(name => entry(name, 'image/jpeg')))
  const media = operations()
  const urls = await Promise.all(names.map(name => media.resolve(name)))
  expect(urls).toEqual(names.map(name => `/media/${name}`))
  expect(byName.mock.calls.map(([, requested]) => requested.length)).toEqual([100, 50])
})

it('rejects every waiting resolve when the lookup fails and asks again later', async () => {
  list.mockResolvedValueOnce(cutShort())
  byName.mockRejectedValueOnce(new Error('offline'))
  const media = operations()
  const settled = await Promise.allSettled([media.resolve('blog/a.jpg'), media.resolve('blog/b.jpg')])
  expect(settled.map(result => result.status)).toEqual(['rejected', 'rejected'])
  expect(byName).toHaveBeenCalledTimes(1)
  byName.mockResolvedValueOnce([entry('blog/a.jpg', 'image/jpeg')])
  expect(await media.resolve('blog/a.jpg')).toBe('/media/blog/a.jpg')
  expect(byName).toHaveBeenCalledTimes(2)
})

it('lets one waiting resolve abort without cancelling the lookup for the other', async () => {
  list.mockResolvedValueOnce(cutShort())
  const pending = deferred<SpaceMediaEntry[]>()
  byName.mockReturnValueOnce(pending.promise)
  const media = operations(), controller = new AbortController()
  const aborted = media.resolve('blog/a.jpg', controller.signal), kept = media.resolve('blog/b.jpg')
  await tick(); await tick()
  controller.abort(new Error('stopped'))
  await expect(aborted).rejects.toThrow('stopped')
  pending.resolve([entry('blog/a.jpg', 'image/jpeg'), entry('blog/b.jpg', 'image/jpeg')])
  expect(await kept).toBe('/media/blog/b.jpg')
  // The aborted name's answer was still kept.
  expect(await media.resolve('blog/a.jpg')).toBe('/media/blog/a.jpg')
  expect(byName).toHaveBeenCalledTimes(1)
})

it('waits on a request in flight instead of sending a name again', async () => {
  list.mockResolvedValueOnce(cutShort())
  const pending = deferred<SpaceMediaEntry[]>()
  byName.mockReturnValueOnce(pending.promise)
  const media = operations()
  const first = media.resolve('blog/a.jpg')
  await tick(); await tick()
  const second = media.resolve('blog/a.jpg')
  await tick()
  pending.resolve([entry('blog/a.jpg', 'image/jpeg')])
  expect(await Promise.all([first, second])).toEqual(['/media/blog/a.jpg', '/media/blog/a.jpg'])
  expect(byName).toHaveBeenCalledTimes(1)
})

it('leaves no unhandled rejection when a waiter aborts before its lookup starts and the lookup then fails', async () => {
  const unhandled: unknown[] = []
  const record = (reason: unknown) => { unhandled.push(reason) }
  process.on('unhandledRejection', record)
  try {
    // The abort lands between the library settling and the resolve joining the lookup, for some number of microtasks after the load.
    for (let hops = 0; hops < 12; hops++) {
      const shared = deferred<SpaceMediaEntry[]>()
      list.mockReturnValueOnce(shared.promise)
      byName.mockRejectedValueOnce(new Error('offline'))
      const media = operations(), controller = new AbortController()
      const pending = media.resolve('blog/a.jpg', controller.signal).catch(() => {})
      shared.resolve(cutShort())
      let chain: Promise<void> = Promise.resolve()
      for (let hop = 0; hop < hops; hop++) chain = chain.then(() => {})
      void chain.then(() => controller.abort())
      await pending
      await tick(); await tick()
    }
  } finally { process.off('unhandledRejection', record) }
  expect(unhandled).toEqual([])
})

it('splits lookups so no request carries more than 6000 encoded characters of names', async () => {
  list.mockResolvedValueOnce(cutShort())
  const names = Array.from({ length: 30 }, (_, index) => `blog/${index}-${(index < 10 ? 'é'.repeat(100) : "'~".repeat(120))}.jpg`)
  const media = operations()
  await Promise.all(names.map(name => media.resolve(name)))
  expect(byName.mock.calls.length).toBeGreaterThan(1)
  for (const [, requested] of byName.mock.calls) expect(new URLSearchParams({ names: requested.join('\n') }).toString().slice('names='.length).length).toBeLessThanOrEqual(6000)
  expect(byName.mock.calls.flatMap(([, requested]) => requested)).toEqual(names)
})

it('skips a name too long to fit in one lookup', async () => {
  list.mockResolvedValueOnce(cutShort())
  const media = operations()
  expect(await media.resolve(`blog/${'~'.repeat(2000)}.jpg`)).toBeUndefined()
  expect(byName).not.toHaveBeenCalled()
})

it('still sends 100 short names in one request', async () => {
  list.mockResolvedValueOnce(cutShort())
  const media = operations()
  await Promise.all(Array.from({ length: 100 }, (_, index) => media.resolve(`blog/s-${index}.jpg`)))
  expect(byName).toHaveBeenCalledTimes(1)
})

it('uses the ordinary listing for known names and when fewer than 500 files exist', async () => {
  list.mockResolvedValueOnce(cutShort())
  expect(await operations().resolve('blog/1.jpg')).toBe('/media/blog/1.jpg')
  list.mockResolvedValueOnce(entries.slice(0, 3))
  expect(await operations().resolve('blog/old.jpg')).toBeUndefined()
  expect(byName).not.toHaveBeenCalled()
})

it('does not look up an empty name or a name with a line break', async () => {
  list.mockResolvedValueOnce(cutShort())
  const media = operations()
  expect(await media.resolve('')).toBeUndefined()
  expect(await media.resolve('blog/a.jpg\nblog/b.jpg')).toBeUndefined()
  expect(await media.resolve('blog/a.jpg\r')).toBeUndefined()
  expect(byName).not.toHaveBeenCalled()
})

it('takes the smallest free number, ignoring case', () => {
  expect(nextMediaName('my-trip', 'png', new Set())).toBe('my-trip-1.png')
  expect(nextMediaName('my-trip', 'png', new Set(['my-trip-1.png', 'MY-TRIP-2.PNG', 'my-trip-4.png']))).toBe('my-trip-3.png')
  expect(nextMediaName('my-trip', 'png', new Set(['my-trip-1.jpg']))).toBe('my-trip-1.png')
})

it('names a nameless picture after the post with the next free number', async () => {
  list.mockResolvedValue([...entries, entry('blog/my-trip-1.png', 'image/png'), entry('other/my-trip-2.png', 'image/png'), entry('blog/My-Trip-3.PNG', 'image/png')])
  const media = operations(), file = picture()
  expect(await media.upload({ file })).toEqual({ name: 'blog/my-trip-2.png', url: '/media/blog/my-trip-2.png', size: 3, kind: 'image' })
  expect(upload).toHaveBeenCalledWith(expect.objectContaining({ file, name: 'my-trip-2.png', space: 'blog' }), undefined)
  // The stored file joins the list, so the next picture gets the next number.
  expect(await media.upload({ file })).toMatchObject({ name: 'blog/my-trip-4.png' })
  expect(list).toHaveBeenCalledTimes(1)
})

it('names it image-1 when the post has no address yet', async () => {
  expect(await operations('').upload({ file: picture('clip', 'video/quicktime') })).toEqual({ name: 'blog/image-1.mov', url: '/media/blog/image-1.mov', size: 3, kind: 'video' })
})

it('keeps a given name', async () => {
  const media = operations(), onProgress = vi.fn(), signal = new AbortController().signal
  expect(await media.upload({ file: picture(), name: 'Cat Photo.PNG', onProgress }, signal)).toMatchObject({ name: 'blog/Cat Photo.PNG', kind: 'image' })
  expect(upload).toHaveBeenCalledWith({ file: expect.any(File), name: 'Cat Photo.PNG', space: 'blog', onProgress }, signal)
  expect(list).not.toHaveBeenCalled()
})

it('adds the stored item to the cached list, replacing one of the same name', async () => {
  const media = operations()
  await media.list('image')
  upload.mockResolvedValueOnce({ name: 'blog/cat.jpg', size: 99, url: '/media/blog/cat.jpg?v=2' })
  await media.upload({ file: picture('cat.jpg', 'image/jpeg'), name: 'cat.jpg' })
  expect(await media.list('image')).toEqual([{ name: 'blog/cat.jpg', url: '/media/blog/cat.jpg?v=2', size: 99, kind: 'image' }])
  expect(await media.resolve('blog/cat.jpg')).toBe('/media/blog/cat.jpg?v=2')
})

it('takes the extension from the file name when the type is unknown', async () => {
  const media = operations()
  expect(await media.upload({ file: picture('song.OGG', 'audio/ogg') })).toMatchObject({ name: 'blog/my-trip-1.ogg', kind: 'video' })
  expect((await failure(media.upload({ file: picture('notes.pdf', 'application/pdf') }))).code).toBe('unsupported_type')
  expect((await failure(media.upload({ file: picture('blob', '') }))).code).toBe('unsupported_type')
  expect(upload).toHaveBeenCalledTimes(1)
})

it('refuses a file over 50 MiB without uploading', async () => {
  expect((await failure(operations().upload({ file: picture('big.png', 'image/png', 50 * 1024 * 1024 + 1) }))).code).toBe('too_large')
  expect(upload).not.toHaveBeenCalled()
  await operations().upload({ file: picture('fits.png', 'image/png', 50 * 1024 * 1024) })
  expect(upload).toHaveBeenCalledTimes(1)
})

it('maps a 413 to too_large', async () => {
  upload.mockRejectedValueOnce(new HttpError('Payload too large', 413))
  expect((await failure(operations().upload({ file: picture(), name: 'a.png' }))).code).toBe('too_large')
})

it('maps the other failures to codes', async () => {
  const cases: [unknown, string, string | undefined][] = [
    [new SignedOutError(), 'signed_out', undefined],
    [new UserChangedError(), 'user_changed', undefined],
    [new HttpError('file already exists', 409), 'name_taken', undefined],
    [new HttpError('The storage of this space is not available. Contact an administrator.', 409), 'server', 'The storage of this space is not available. Contact an administrator.'],
    [new HttpError('The space became private during the upload. Upload the file again.', 409), 'server', 'The space became private during the upload. Upload the file again.'],
    [new HttpError('Wrong type', 415), 'unsupported_type', undefined],
    [new HttpError("File type 'exe' is not allowed", 400), 'server', "File type 'exe' is not allowed"],
    [new HttpError('The upload stopped sending data. Try again.', 400), 'server', 'The upload stopped sending data. Try again.'],
    [new HttpError('HTTP 504', 504), 'timed_out', undefined],
    [new HttpError("Could not upload a.png: the site's upload limit is reached.", 507), 'over_limit', "Could not upload a.png: the site's upload limit is reached."],
    [new NetworkError(), 'no_response', undefined],
    [new TypeError("Cannot read properties of undefined (reading 'name')"), 'server', undefined],
    [new Error('odd'), 'server', undefined],
  ]
  for (const [cause, code, detail] of cases) {
    upload.mockRejectedValueOnce(cause)
    const error = await failure(operations().upload({ file: picture(), name: 'a.png' }))
    expect([error.code, error.detail]).toEqual([code, detail])
  }
})

it('rethrows an abort unchanged', async () => {
  const controller = new AbortController(), reason = new DOMException('Stopped', 'AbortError')
  upload.mockImplementationOnce((_request, signal) => new Promise((_resolve, reject) => signal!.addEventListener('abort', () => reject(signal!.reason))))
  const pending = operations().upload({ file: picture(), name: 'a.png' }, controller.signal)
  controller.abort(reason)
  await expect(pending).rejects.toBe(reason)

  // An abort while the list loads stops before uploading.
  const waiting = deferred<SpaceMediaEntry[]>(), early = new AbortController()
  list.mockReturnValueOnce(waiting.promise)
  const nameless = operations().upload({ file: picture() }, early.signal)
  early.abort()
  await expect(nameless).rejects.toMatchObject({ name: 'AbortError' })
  expect(upload).toHaveBeenCalledTimes(1)
})

it('gives a named file the extension of its type', async () => {
  const media = operations()
  await media.upload({ file: picture('clip.png', 'image/png'), name: 'photo.jpg' })
  await media.upload({ file: picture('x.jpg', 'image/jpeg'), name: 'photo.JPEG' })
  await media.upload({ file: picture('x.jpg', 'image/jpeg'), name: 'photo.jpg' })
  await media.upload({ file: picture('x', 'image/webp'), name: 'photo' })
  await media.upload({ file: picture('x', 'image/png'), name: 'shot.PNG' })
  expect(upload.mock.calls.map(([request]) => request.name)).toEqual(['photo.png', 'photo.JPEG', 'photo.jpg', 'photo.webp', 'shot.PNG'])
})

it('gives overlapping nameless uploads different names', async () => {
  list.mockResolvedValue([entry('blog/trip-1.png', 'image/png')])
  const first = deferred<{ name: string; size: number; url: string }>()
  upload.mockReturnValueOnce(first.promise)
  const media = operations('trip')
  const one = media.upload({ file: picture() })
  await vi.waitFor(() => expect(upload).toHaveBeenCalledTimes(1))
  const two = media.upload({ file: picture() })
  await vi.waitFor(() => expect(upload).toHaveBeenCalledTimes(2))
  expect(upload.mock.calls.map(([request]) => request.name)).toEqual(['trip-2.png', 'trip-3.png'])
  first.reject(new NetworkError())
  await expect(one).rejects.toMatchObject({ code: 'no_response' })
  await two
  // A failed upload gives its name back.
  await media.upload({ file: picture() })
  expect(upload.mock.calls[2]![0].name).toBe('trip-2.png')
})

it('reads only known types from the type table', async () => {
  await operations('trip').upload({ file: picture('pic.png', 'constructor') })
  expect(upload.mock.calls[0]![0].name).toBe('trip-1.png')
})

it('turns the post address into a file stem', async () => {
  const sent = async (prefix: string) => { upload.mockClear(); await operations(prefix).upload({ file: picture() }); return upload.mock.calls[0]![0].name }
  expect(await sent('..trip')).toBe('trip-1.png')
  expect(await sent('a/b')).toBe('a-b-1.png')
  expect(await sent('Été à Paris')).toBe('ete-a-paris-1.png')
  expect(await sent('a'.repeat(300))).toBe(`${'a'.repeat(100)}-1.png`)
  expect(await sent(`${'a'.repeat(99)}-${'b'.repeat(200)}`)).toBe(`${'a'.repeat(99)}-1.png`)
  expect(await sent('../..')).toBe('image-1.png')
})

it('shows an upload that finished during the first list load in later lists', async () => {
  const waiting = deferred<SpaceMediaEntry[]>()
  list.mockReturnValueOnce(waiting.promise)
  const media = operations()
  const early = media.list('image')
  await media.upload({ file: picture(), name: 'new.png' })
  waiting.resolve(entries)
  await early
  expect((await media.list('image')).map(item => item.name)).toEqual(['blog/cat.jpg', 'blog/new.png'])
})

it('replaces only a media extension in a given name', async () => {
  const media = operations()
  await media.upload({ file: picture('x', 'image/png'), name: 'Screenshot 2026.11.15' })
  await media.upload({ file: picture('x', 'image/png'), name: 'photo.jpg' })
  await media.upload({ file: picture('x', 'image/png'), name: 'notes.txt' })
  await media.upload({ file: picture('x', 'video/quicktime'), name: 'clip.MOV' })
  expect(upload.mock.calls.map(([request]) => request.name)).toEqual(['Screenshot 2026.11.15.png', 'photo.png', 'notes.txt.png', 'clip.MOV'])
})

it('gives nameless uploads started together different names', async () => {
  for (const loadedFirst of [false, true]) {
    list.mockResolvedValue([entry('blog/trip-1.png', 'image/png')])
    upload.mockClear()
    const media = operations('trip'), file = picture()
    if (loadedFirst) await media.list('image')
    await Promise.all([media.upload({ file }), media.upload({ file })])
    expect(upload.mock.calls.map(([request]) => request.name)).toEqual(['trip-2.png', 'trip-3.png'])
  }
})

it('cleans the dots off a given name', async () => {
  list.mockResolvedValue([entry('blog/trip-1.png', 'image/png')])
  const sent = async (name: string) => { upload.mockClear(); await operations('trip').upload({ file: picture(), name }); return upload.mock.calls[0]![0].name }
  expect(await sent('photo.')).toBe('photo.png')
  expect(await sent('.png')).toBe('trip-2.png')
  expect(await sent('')).toBe('trip-2.png')
  expect(await sent('.hidden.png')).toBe('hidden.png')
})

it('counts ogg and ogv as the same type', async () => {
  await operations().upload({ file: picture('x', 'video/ogg'), name: 'a.ogg' })
  await operations().upload({ file: picture('song.ogg', 'audio/ogg'), name: 'song.ogg' })
  expect(upload.mock.calls.map(([request]) => request.name)).toEqual(['a.ogg', 'song.ogg'])
})

it('reports no response when the list cannot load before a nameless upload', async () => {
  list.mockRejectedValueOnce(new TypeError('Failed to fetch'))
  expect((await failure(operations().upload({ file: picture() }))).code).toBe('no_response')
  expect(upload).not.toHaveBeenCalled()
})

it('refuses a given name whose extension an unknown type cannot use', async () => {
  expect((await failure(operations().upload({ file: picture('notes.pdf', 'application/pdf'), name: 'notes.txt' }))).code).toBe('unsupported_type')
  expect(upload).not.toHaveBeenCalled()
})

it('releases the name of an aborted nameless upload', async () => {
  list.mockResolvedValue([entry('blog/trip-1.png', 'image/png')])
  upload.mockImplementationOnce((_request, signal) => new Promise((_resolve, reject) => signal!.addEventListener('abort', () => reject(signal!.reason))))
  const media = operations('trip'), controller = new AbortController()
  const first = media.upload({ file: picture() }, controller.signal)
  await vi.waitFor(() => expect(upload).toHaveBeenCalledTimes(1))
  controller.abort()
  await expect(first).rejects.toMatchObject({ name: 'AbortError' })
  await media.upload({ file: picture() })
  expect(upload.mock.calls.map(([request]) => request.name)).toEqual(['trip-2.png', 'trip-2.png'])
})

it('names a picture after the post when its given name would be over 255 bytes once typed', async () => {
  const media = operations()
  // 252 bytes, and 256 once the type's `.png` is added after the non-media `.v11`.
  const given = `${'a'.repeat(248)}.v11`
  expect(await media.upload({ file: picture(), name: given })).toMatchObject({ name: 'blog/my-trip-1.png' })
  expect(upload).toHaveBeenLastCalledWith(expect.objectContaining({ name: 'my-trip-1.png' }), undefined)
  // 255 bytes once typed is kept.
  const fits = `${'a'.repeat(247)}.v11`
  await media.upload({ file: picture(), name: fits })
  expect(upload).toHaveBeenLastCalledWith(expect.objectContaining({ name: `${fits}.png` }), undefined)
  // A multi-byte name counts its bytes, not its characters.
  await media.upload({ file: picture(), name: `${'é'.repeat(126)}.png` })
  expect(upload).toHaveBeenLastCalledWith(expect.objectContaining({ name: 'my-trip-2.png' }), undefined)
})

it('reports the upload usage the server applies, through the gate', async () => {
  const usage = vi.mocked(getUploadUsage), none = { used_bytes: 0, allowance_bytes: null, site_used_bytes: null, site_cap_bytes: null, free_space_floor_bytes: null }
  usage.mockResolvedValueOnce({ ...none, used_bytes: 5, allowance_bytes: 10 })
  const gate = vi.fn(openGate)
  const media = createPostMediaOperations({ gate: gate as typeof openGate, space: 'blog', namePrefix: () => 'x' })
  expect(await media.uploadUsage!()).toEqual({ scope: 'account', used: 5, limit: 10 })
  expect(gate).toHaveBeenCalledTimes(1)
  usage.mockResolvedValueOnce({ ...none, used_bytes: 5, site_used_bytes: 7, site_cap_bytes: 20 })
  expect(await media.uploadUsage!()).toEqual({ scope: 'site', used: 7, limit: 20 })
  usage.mockResolvedValueOnce(none)
  expect(await media.uploadUsage!()).toBeUndefined()
  const controller = new AbortController(), reason = new DOMException('Stopped', 'AbortError')
  usage.mockReturnValueOnce(new Promise(() => {}))
  const pending = media.uploadUsage!(controller.signal)
  controller.abort(reason)
  await expect(pending).rejects.toBe(reason)
})

it('reads the library alt text and caption of a file, empty when unset', async () => {
  const metadata = vi.mocked(getMediaMetadata)
  metadata.mockReset().mockResolvedValueOnce({ alt_text: 'A grey cat', caption: 'Mochi', can_edit: true }).mockResolvedValueOnce({ alt_text: null, can_edit: true })
  const media = operations()
  expect(await media.details!('blog/cat.jpg')).toEqual({ alt: 'A grey cat', caption: 'Mochi' })
  expect(metadata).toHaveBeenLastCalledWith('blog/cat.jpg')
  expect(await media.details!('blog/bare.jpg')).toEqual({ alt: '', caption: '' })
  metadata.mockRejectedValueOnce(new Error('offline'))
  await expect(media.details!('blog/cat.jpg')).rejects.toThrow('offline')
})
