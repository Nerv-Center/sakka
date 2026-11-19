import { describe, expect, it, vi } from 'vitest'
import { createUploadQueue, mapRawOffset, uploadableFiles, uploadNames, type UploadSlot } from './media-uploads'
import { createSourceSession } from './source-session'
import { PASTE_LIMITS } from './clipboard-content'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import { MediaUploadError, type EditorMediaOperations, type MediaItem, type MediaUpload } from './editor-host'
import type { RawEdit } from './types'

const edit = (from: number, to: number, insert: string, expected = 'x'.repeat(to - from)): RawEdit => ({ range: { from, to }, expected, insert })
const file = (name: string, type = 'image/png') => new File(['x'], name, { type })
const tick = () => new Promise(resolve => setTimeout(resolve, 0))
type Upload = { request: MediaUpload; signal?: AbortSignal; resolve(item: MediaItem): void; reject(error: unknown): void }

/** A queue over a session with body `body`, an upload that waits for the test and an insert that records its calls. */
function harness(body = 'First\n\nSecond', result: () => 'inserted' | 'retry' | 'refused' = () => 'inserted') {
  const session = createSourceSession(documentFixture(body)), uploads: Upload[] = [], inserted: { item: MediaItem; at: number }[] = [], notInserted: string[] = []
  let slots: readonly UploadSlot[] = []
  const media: EditorMediaOperations = { list: async () => [], resolve: async () => undefined,
    upload: (request, signal) => new Promise((resolve, reject) => { uploads.push({ request, signal, resolve, reject }) }) }
  const queue = createUploadQueue({ session, media, current: () => Promise.resolve(), insert: (item, at) => { inserted.push({ item, at }); return result() }, onChange: next => { slots = next },
    onNotInserted: name => notInserted.push(name) })
  return { session, uploads, inserted, notInserted, queue, slots: () => slots }
}
const item = (name: string): MediaItem => ({ name, url: `/media/${name}`, size: 1, kind: 'image' })

describe('mapRawOffset', () => {
  it('maps the drop point through edits and undo above it', () => {
    expect(mapRawOffset(7, [edit(0, 0, 'ab')])).toBe(9)
    expect(mapRawOffset(7, [edit(2, 7, '')])).toBe(2)
    expect(mapRawOffset(7, [edit(5, 9, 'y')])).toBe(5)
    expect(mapRawOffset(7, [edit(0, 1, 'abc'), edit(5, 9, 'y')])).toBe(7)
    expect(mapRawOffset(7, [edit(7, 7, 'abc')])).toBe(7)
    expect(mapRawOffset(7, [edit(7, 7, 'abc')], 'after')).toBe(10)
    expect(mapRawOffset(7, [edit(7, 9, 'abc')])).toBe(7)
    expect(mapRawOffset(7, [edit(8, 8, 'abc')])).toBe(7)

    const { session, queue, slots } = harness()
    queue.add([file('cat.png')], 7, ['cat.png'])
    expect(slots()[0]!.at).toBe(7)
    session.transact({ baseRevision: 0, origin: 'visual', edits: [edit(5, 5, '!!', '')], selection: { anchor: 5, head: 5, affinity: 'after' }, historyGroup: 'typing' })
    expect(slots()[0]!.at).toBe(9)
    session.undo()
    expect(slots()[0]!.at).toBe(7)
    session.redo()
    expect(slots()[0]!.at).toBe(9)
    queue.dispose()
  })
})

describe('createUploadQueue', () => {
  it('uploads one file at a time in drop order', async () => {
    const { uploads, inserted, queue, slots } = harness()
    queue.add([file('cat.png'), file('dog.png')], 7, ['cat.png', 'dog.png'])
    expect(uploads.map(upload => upload.request.file.name)).toEqual(['cat.png'])
    expect(slots().map(slot => [slot.file.name, slot.status])).toEqual([['cat.png', 'uploading'], ['dog.png', 'uploading']])
    uploads[0]!.request.onProgress?.(2, 5)
    expect(slots()[0]).toMatchObject({ loaded: 2, total: 5 })
    uploads[0]!.resolve(item('blog/cat.png'))
    await tick()
    expect(inserted.map(entry => entry.item.name)).toEqual(['blog/cat.png'])
    expect(uploads.map(upload => upload.request.file.name)).toEqual(['cat.png', 'dog.png'])
    uploads[1]!.resolve(item('blog/dog.png'))
    await tick()
    expect(inserted.map(entry => entry.item.name)).toEqual(['blog/cat.png', 'blog/dog.png'])
    expect(slots()).toEqual([])
  })
  it('inserts the file under the name the server returned', async () => {
    const { uploads, inserted, queue } = harness()
    queue.add([file('cat.png')], 7, [undefined])
    expect(uploads[0]!.request.name).toBeUndefined()
    uploads[0]!.resolve(item('blog/a-story-1.png'))
    await tick()
    expect(inserted).toEqual([{ item: item('blog/a-story-1.png'), at: 7 }])
  })
  it('keeps a failed upload with its reason until Retry or Remove', async () => {
    const { uploads, queue, slots } = harness()
    queue.add([file('cat.png'), file('dog.png')], 7, ['cat.png', 'dog.png'])
    uploads[0]!.reject(new MediaUploadError('too_large'))
    await tick()
    expect(slots()[0]).toMatchObject({ status: 'failed', error: new MediaUploadError('too_large') })
    expect(slots()[0]!.error?.code).toBe('too_large')
    // The next file goes on while the failed one waits.
    expect(uploads.map(upload => upload.request.file.name)).toEqual(['cat.png', 'dog.png'])
    uploads[1]!.reject(new Error('offline'))
    await tick()
    expect(slots()[1]!.error?.code).toBe('server')
    queue.remove(slots()[0]!.id)
    expect(slots().map(slot => slot.file.name)).toEqual(['dog.png'])
  })
  it('Retry uploads the same file again', async () => {
    const { uploads, inserted, queue, slots } = harness()
    const cat = file('cat.png')
    queue.add([cat], 7, ['cat.png'])
    uploads[0]!.reject(new MediaUploadError('no_response'))
    await tick()
    queue.retry(slots()[0]!.id)
    expect(slots()[0]).toMatchObject({ status: 'uploading', loaded: 0 })
    expect(slots()[0]!.error).toBeUndefined()
    expect(uploads).toHaveLength(2)
    expect(uploads[1]!.request.file).toBe(cat)
    expect(uploads[1]!.request.name).toBe('cat.png')
    uploads[1]!.resolve(item('blog/cat.png'))
    await tick()
    expect(inserted.map(entry => entry.item.name)).toEqual(['blog/cat.png'])
  })
  it('Remove stops a running upload and starts the next', async () => {
    const { uploads, queue, slots } = harness()
    queue.add([file('cat.png'), file('dog.png')], 7, ['cat.png', 'dog.png'])
    queue.remove(slots()[0]!.id)
    expect(uploads[0]!.signal?.aborted).toBe(true)
    expect(uploads.map(upload => upload.request.file.name)).toEqual(['cat.png', 'dog.png'])
    uploads[0]!.reject(uploads[0]!.signal!.reason)
    await tick()
    expect(slots().map(slot => [slot.file.name, slot.status])).toEqual([['dog.png', 'uploading']])
  })
  it('waits for the view before each insert, and tries again at most 3 times', async () => {
    let release: () => void = () => {}
    const session = createSourceSession(documentFixture('First\n\nSecond'))
    const uploads: Upload[] = [], insert = vi.fn(() => 'retry' as const), onNotInserted = vi.fn()
    let slots: readonly UploadSlot[] = []
    const queue = createUploadQueue({ session, insert, onChange: next => { slots = next }, onNotInserted,
      current: () => new Promise(resolve => { release = resolve }),
      media: { list: async () => [], resolve: async () => undefined, upload: (request, signal) => new Promise((resolve, reject) => { uploads.push({ request, signal, resolve, reject }) }) } })
    queue.add([file('cat.png')], 7, ['cat.png'])
    uploads[0]!.resolve(item('blog/cat.png'))
    await tick()
    expect(insert).not.toHaveBeenCalled()
    expect(slots[0]).toMatchObject({ status: 'uploading', loaded: 1, total: 1 })
    for (let attempt = 1; attempt <= 4; attempt++) {
      expect(onNotInserted).not.toHaveBeenCalled()
      release(); await tick(); expect(insert).toHaveBeenCalledTimes(attempt)
    }
    expect(slots).toEqual([])
    expect(onNotInserted.mock.calls).toEqual([['cat.png']])
  })
  it('reports an insert that throws, and starts the next upload', async () => {
    let calls = 0
    const { uploads, notInserted, queue, slots } = harness(undefined, () => { if (++calls === 1) throw new Error('planner'); return 'inserted' })
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    queue.add([file('cat.png'), file('dog.png')], 7, ['cat.png', 'dog.png'])
    uploads[0]!.resolve(item('blog/cat.png'))
    await tick()
    expect(notInserted).toEqual(['cat.png'])
    expect(logged).toHaveBeenCalledWith(expect.any(Error))
    expect(slots().map(slot => slot.file.name)).toEqual(['dog.png'])
    expect(uploads.map(upload => upload.request.file.name)).toEqual(['cat.png', 'dog.png'])
    uploads[1]!.resolve(item('blog/dog.png'))
    await tick()
    expect(slots()).toEqual([])
    expect(notInserted).toEqual(['cat.png'])
    logged.mockRestore()
  })
  it('reports a wait for the view that fails, and starts the next upload', async () => {
    const session = createSourceSession(documentFixture('First\n\nSecond')), uploads: Upload[] = [], notInserted: string[] = []
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    const queue = createUploadQueue({ session, insert: () => 'inserted', onChange() {}, onNotInserted: name => notInserted.push(name), current: () => Promise.reject(new Error('gone')),
      media: { list: async () => [], resolve: async () => undefined, upload: (request, signal) => new Promise((resolve, reject) => { uploads.push({ request, signal, resolve, reject }) }) } })
    queue.add([file('cat.png'), file('dog.png')], 7, [undefined, 'dog.png'])
    uploads[0]!.resolve(item('blog/cat.png'))
    await tick()
    expect(notInserted).toEqual(['cat.png'])
    expect(uploads).toHaveLength(2)
    logged.mockRestore()
  })
  it('does nothing after dispose', async () => {
    const { uploads, inserted, queue } = harness()
    queue.add([file('cat.png')], 7, ['cat.png'])
    queue.dispose()
    expect(uploads[0]!.signal?.aborted).toBe(true)
    uploads[0]!.resolve(item('blog/cat.png'))
    await tick()
    expect(inserted).toEqual([])
  })
  it('places the second file of a drop after the first', async () => {
    const at = 7, inserted: string[] = []
    const session = createSourceSession(documentFixture('First\n\nSecond'))
    const uploads: Upload[] = []
    const queue = createUploadQueue({ session, current: () => Promise.resolve(), onChange() {},
      media: { list: async () => [], resolve: async () => undefined, upload: request => new Promise(resolve => { uploads.push({ request, resolve, reject() {} }) }) },
      insert(media, offset) {
        const text = `[${media.name}]`
        inserted.push(`${media.name}@${offset}`)
        session.transact({ baseRevision: session.snapshot().revision, origin: 'toolbar', edits: [edit(offset, offset, text, '')], selection: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: media.name })
        return 'inserted'
      } })
    queue.add([file('cat.png'), file('dog.png')], at, ['cat.png', 'dog.png'])
    uploads[0]!.resolve(item('cat.png')); await tick()
    uploads[1]!.resolve(item('dog.png')); await tick()
    expect(session.snapshot().document.body).toBe('First\n\n[cat.png][dog.png]Second')
    expect(inserted).toEqual(['cat.png@7', 'dog.png@16'])
  })
})

describe('uploadNames', () => {
  const html = (src: string) => `<meta charset="utf-8"><img src="${src}" alt="">`
  it('names a pasted image.png from the copied image address', () => {
    expect(uploadNames([file('image.png')], html('https://x.org/a/sunset%20view.jpg?w=2'), 'paste')).toEqual(['sunset view.jpg'])
    expect(uploadNames([file('IMAGE.PNG')], html('https://x.org/a/photo#top'), 'paste')).toEqual(['photo.PNG'])
    expect(uploadNames([file('image.webp', 'image/webp')], html('https://x.org/a/%E0%A4%A.webp'), 'paste')).toEqual(['%E0%A4%A.webp'])
  })
  it('leaves a nameless pasted picture for the host to name', () => {
    expect(uploadNames([file('image.png')], undefined, 'paste')).toEqual([undefined])
    expect(uploadNames([file('image.png')], '<p>text</p>', 'paste')).toEqual([undefined])
    expect(uploadNames([file('image.png')], html('data:image/png;base64,AAAA'), 'paste')).toEqual([undefined])
    expect(uploadNames([file('image.png')], html('blob:https://x.org/1234'), 'paste')).toEqual([undefined])
    expect(uploadNames([file('image.png')], html('https://x.org/'), 'paste')).toEqual([undefined])
    expect(uploadNames([file('image.png')], html('https://x.org/a/b%2Fc.png'), 'paste')).toEqual([undefined])
    expect(uploadNames([file('image.png')], html('relative/cat.png'), 'paste')).toEqual([undefined])
  })
  it('does not read copied HTML over the paste limit for a name', () => {
    const parse = vi.spyOn(DOMParser.prototype, 'parseFromString')
    try {
      const large = html('https://x.org/a/cat.png') + `<!--${'x'.repeat(PASTE_LIMITS.maxInputBytes)}-->`
      expect(uploadNames([file('image.png')], large, 'paste')).toEqual([undefined])
      expect(parse).not.toHaveBeenCalled()
    } finally { parse.mockRestore() }
  })
  it('leaves names the server refuses for the host to choose', () => {
    const name = (src: string) => uploadNames([file('image.png')], html(src), 'paste')[0]
    expect(name('https://x.org/a/a%00b.png')).toBeUndefined()
    expect(name('https://x.org/a/a%0Ab.png')).toBeUndefined()
    expect(name('https://x.org/a/a%7Fb.png')).toBeUndefined()
    expect(name('https://x.org/a/a..b.png')).toBeUndefined()
    expect(name('https://x.org/a/a%C2%85b.png')).toBeUndefined()
    expect(name('https://x.org/a/a%C2%9Fb.png')).toBeUndefined()
    expect(name('javascript:alert(1)')).toBeUndefined()
    expect(name('ftp://x.org/a/cat.png')).toBeUndefined()
    expect(name('https://x.org/a/b%5Cc.png')).toBeUndefined()
    // The host checks the length of the name it forms.
    expect(name(`https://x.org/a/${'a'.repeat(5000)}.png`)).toBe(`${'a'.repeat(5000)}.png`)
    expect(name('file:///C:/Users/x/photo.png')).toBe('photo.png')
    expect(name('http://x.org/a/cat.png')).toBe('cat.png')
  })
  it('keeps a pasted file with its own name', () => {
    expect(uploadNames([file('holiday.png')], html('https://x.org/a/other.png'), 'paste')).toEqual(['holiday.png'])
  })
  it('keeps a dropped file named image.png', () => {
    expect(uploadNames([file('image.png'), file('cat.png')], html('https://x.org/a/other.png'), 'drop')).toEqual(['image.png', 'cat.png'])
  })
})

describe('uploadableFiles', () => {
  it('skips files that are not images or videos', () => {
    const notes = file('notes.txt', 'text/plain'), cat = file('cat.png'), clip = file('clip.OGG', ''), shot = file('shot', 'image/jpeg'), doc = file('a.pdf', 'application/pdf')
    expect(uploadableFiles([notes, cat, clip, shot, doc])).toEqual({ accepted: [cat, clip, shot], skipped: [notes, doc] })
  })
})
