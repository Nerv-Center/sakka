import { beforeEach, expect, it, vi } from 'vitest'
import { listSpaceMedia } from '../../api/media'
import { createPostMediaOperations } from './media-operations'
import { deferred } from './test-fixtures'
import type { SpaceMediaEntry } from '../../api/types'

vi.mock('../../api/media', () => ({ listSpaceMedia: vi.fn() }))
const list = vi.mocked(listSpaceMedia)
const entry = (filename: string, content_type: string, size = 10): SpaceMediaEntry => ({ filename, url: `/media/${filename}`, size, content_type, is_private: false })
const entries = [entry('blog/cat.jpg', 'image/jpeg', 11), entry('blog/clip.mp4', 'video/mp4', 22), entry('blog/old.MOV', 'application/octet-stream', 33), entry('blog/notes.pdf', 'application/pdf')]
beforeEach(() => { list.mockReset(); list.mockResolvedValue(entries) })
const operations = () => createPostMediaOperations({ space: 'blog', namePrefix: () => 'blog/' })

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

it('cannot tell a missing name from one past the first 500 files', async () => {
  list.mockResolvedValueOnce(Array.from({ length: 500 }, (_, index) => entry(`blog/${index}.jpg`, 'image/jpeg')))
  await expect(operations().resolve('blog/old.jpg')).rejects.toThrow('not in the first 500 files')
  list.mockResolvedValueOnce(entries.slice(0, 3))
  expect(await operations().resolve('blog/old.jpg')).toBeUndefined()
})
