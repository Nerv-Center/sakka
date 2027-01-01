import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { HttpError, SignedOutError, UserChangedError } from './http-error'
import { MAX_MEDIA_FILE_BYTES, NetworkError, uploadMediaFile } from './media-upload'
import { expectSignedInUser, onUserChanged } from './http-request'
import { UPLOAD_EXTENSIONS } from '@/utils/media-extensions'
import { contractMode } from './validate'
import { removeToken } from '@/utils/auth'

vi.mock('../router', () => ({ router: { push: vi.fn(async () => {}), currentRoute: { value: { meta: {} } } } }))
vi.mock('@/utils/auth', () => ({ removeToken: vi.fn() }))

type Listener = ((event: { lengthComputable: boolean; loaded: number; total: number }) => void) | null

/** Records one request and lets the test answer it. */
class FakeXhr {
  static last: FakeXhr
  method = ''; url = ''; body: FormData | undefined; withCredentials = false; aborted = false
  headers: Record<string, string> = {}
  status = 0; responseText = ''
  onload: (() => void) | null = null; onerror: (() => void) | null = null; ontimeout: (() => void) | null = null; onabort: (() => void) | null = null
  upload: { onprogress: Listener; onload: Listener } = { onprogress: null, onload: null }
  constructor() { FakeXhr.last = this }
  open(method: string, url: string) { this.method = method; this.url = url }
  /** Like the browser's, it throws before `open`. */
  setRequestHeader(name: string, value: string) { if (!this.method) throw new DOMException('The object is not opened', 'InvalidStateError'); this.headers[name] = value }
  send(body: FormData) { this.body = body }
  abort() { this.aborted = true; this.onabort?.() }
  progress(loaded: number, total: number, lengthComputable = true) { this.upload.onprogress?.({ lengthComputable, loaded, total }) }
  finishUpload(total: number, lengthComputable = true) { this.upload.onload?.({ lengthComputable, loaded: lengthComputable ? total : 0, total: lengthComputable ? total : 0 }) }
  respond(status: number, body: unknown) { this.status = status; this.responseText = typeof body === 'string' ? body : JSON.stringify(body); this.onload?.() }
}

beforeEach(() => { vi.stubGlobal('XMLHttpRequest', FakeXhr); vi.mocked(removeToken).mockReset() })
afterEach(() => vi.unstubAllGlobals())

const picture = () => new File([new Uint8Array([1, 2, 3])], 'image.png', { type: 'image/png' })

it('sends the file under the chosen name with the space', async () => {
  const pending = uploadMediaFile({ file: picture(), name: 'my-trip-1.png', space: 'blog' })
  const xhr = FakeXhr.last
  expect(xhr.method).toBe('POST')
  expect(xhr.url).toBe('/api/media')
  expect(xhr.withCredentials).toBe(true)
  // The server scopes only the file fields that follow `space`.
  expect([...xhr.body!.keys()]).toEqual(['space', 'files'])
  expect(xhr.body?.get('space')).toBe('blog')
  const sent = xhr.body?.get('files') as File
  expect(sent.name).toBe('my-trip-1.png')
  expect(sent.type).toBe('image/png')
  expect(sent.size).toBe(3)
  xhr.respond(200, [{ name: 'blog/my-trip-1.png', size: 3, url: '/media/blog/my-trip-1.png' }])
  await pending
})

it('names the user a page expects while one is registered, and none after the release', async () => {
  const release = expectSignedInUser('7')
  const named = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  expect(FakeXhr.last.headers).toEqual({ 'X-Sakka-Expected-User': '7' })
  FakeXhr.last.respond(200, [{ name: 'blog/a.png', size: 3, url: '/media/blog/a.png' }])
  await named
  release()
  const unnamed = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  expect(FakeXhr.last.headers).toEqual({})
  FakeXhr.last.respond(200, [{ name: 'blog/a.png', size: 3, url: '/media/blog/a.png' }])
  await unnamed
})

it('reports upload progress', async () => {
  const onProgress = vi.fn()
  const pending = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog', onProgress })
  const xhr = FakeXhr.last
  xhr.progress(1, 3)
  xhr.progress(2, 0, false)
  xhr.progress(2, 3)
  xhr.finishUpload(3)
  xhr.respond(200, [{ name: 'blog/a.png', size: 3, url: '/media/blog/a.png' }])
  await pending
  expect(onProgress.mock.calls).toEqual([[1, 3], [2, 3], [3, 3]])
})

it('reports the file size once when no progress event has a total', async () => {
  const onProgress = vi.fn()
  const pending = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog', onProgress })
  const xhr = FakeXhr.last
  xhr.progress(1, 0, false)
  xhr.finishUpload(0, false)
  xhr.respond(200, [{ name: 'blog/a.png', size: 3, url: '/media/blog/a.png' }])
  await pending
  expect(onProgress.mock.calls).toEqual([[3, 3]])
})

it('returns the name the server stored', async () => {
  const pending = uploadMediaFile({ file: picture(), name: 'cat.png', space: 'blog' })
  FakeXhr.last.respond(200, [{ name: 'blog/cat-2.png', size: 3, url: '/media/blog/cat-2.png' }])
  expect(await pending).toEqual({ name: 'blog/cat-2.png', size: 3, url: '/media/blog/cat-2.png' })
})

it('rejects a reply without a media entry', async () => {
  const empty = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  FakeXhr.last.respond(200, [])
  await expect(empty).rejects.toMatchObject({ message: 'The server returned no media entry', status: 200 })
  const wrong = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  FakeXhr.last.respond(201, [{ name: 'a.png' }])
  await expect(wrong).rejects.toMatchObject({ message: 'The server returned no media entry', status: 201 })

  // Production builds report a contract mismatch without throwing; the upload still refuses it.
  const found = contractMode.throwOnMismatch
  contractMode.throwOnMismatch = false
  try {
    const loose = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
    FakeXhr.last.respond(200, [{ name: 'a.png' }])
    await expect(loose).rejects.toMatchObject({ message: 'The server returned no media entry', status: 200 })
  } finally { contractMode.throwOnMismatch = found }
})

it('signs out on 401', async () => {
  const { router } = await import('../router')
  const pending = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  FakeXhr.last.respond(401, { error: 'Session is no longer valid.' })
  await expect(pending).rejects.toBeInstanceOf(SignedOutError)
  expect(removeToken).toHaveBeenCalledTimes(1)
  await vi.waitFor(() => expect(router.push).toHaveBeenCalledWith('/login'))
})

it('tells another user signed in apart from an ended session on a 401', async () => {
  const changed = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  FakeXhr.last.respond(401, { error: 'A different user is signed in.', code: 'user_changed' })
  await expect(changed).rejects.toBeInstanceOf(UserChangedError)
  for (const body of [{ error: 'Session is no longer valid.' }, 'not json']) {
    const ended = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
    FakeXhr.last.respond(401, body)
    const error = await ended.catch((reason: unknown) => reason)
    expect(error).toBeInstanceOf(SignedOutError)
    expect(error).not.toBeInstanceOf(UserChangedError)
  }
})

it('throws the server message on other errors', async () => {
  const known = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  FakeXhr.last.respond(400, { error: "File 'a.png' exceeds maximum size of 50 MB", code: 'too_big' })
  const error = await known.catch((cause: unknown) => cause)
  expect(error).toBeInstanceOf(HttpError)
  expect(error).toMatchObject({ message: "File 'a.png' exceeds maximum size of 50 MB", status: 400, code: 'too_big' })

  const unreadable = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  FakeXhr.last.respond(500, '<html>Internal error</html>')
  await expect(unreadable).rejects.toMatchObject({ message: 'HTTP 500', status: 500, code: undefined })
})

it('throws a NetworkError, a TypeError, when the network fails', async () => {
  const failed = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  FakeXhr.last.onerror?.()
  const error = await failed.catch((cause: unknown) => cause)
  expect(error).toBeInstanceOf(NetworkError)
  expect(error).toBeInstanceOf(TypeError)
  expect(error).toMatchObject({ message: 'Network request failed' })
  const slow = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  FakeXhr.last.ontimeout?.()
  await expect(slow).rejects.toBeInstanceOf(NetworkError)
})

it('aborts when the signal fires', async () => {
  const controller = new AbortController()
  const pending = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' }, controller.signal)
  const xhr = FakeXhr.last
  const reason = new DOMException('Stopped', 'AbortError')
  controller.abort(reason)
  expect(xhr.aborted).toBe(true)
  await expect(pending).rejects.toBe(reason)

  // A signal that already fired sends nothing.
  const before = new AbortController()
  before.abort()
  const sent = vi.fn()
  vi.stubGlobal('XMLHttpRequest', class extends FakeXhr { send() { sent() } })
  await expect(uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' }, before.signal)).rejects.toMatchObject({ name: 'AbortError' })
  expect(sent).not.toHaveBeenCalled()
})

it('ignores an abort after the response and stops listening', async () => {
  const controller = new AbortController(), remove = vi.spyOn(controller.signal, 'removeEventListener')
  const pending = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' }, controller.signal)
  const xhr = FakeXhr.last
  xhr.respond(200, [{ name: 'blog/a.png', size: 3, url: '/media/blog/a.png' }])
  controller.abort()
  expect(xhr.aborted).toBe(false)
  expect(remove).toHaveBeenCalledWith('abort', expect.any(Function))
  expect(await pending).toEqual({ name: 'blog/a.png', size: 3, url: '/media/blog/a.png' })
})

it('names the accepted extensions and the size limit', () => {
  expect([...UPLOAD_EXTENSIONS].sort()).toEqual(['avif', 'gif', 'jpeg', 'jpg', 'mov', 'mp4', 'ogg', 'ogv', 'png', 'svg', 'webm', 'webp'])
  expect(MAX_MEDIA_FILE_BYTES).toBe(50 * 1024 * 1024)
})

it('tells the app that another user is signed in, as a change the user made', async () => {
  const told = vi.fn(), stop = onUserChanged(told)
  const sent = uploadMediaFile({ file: picture(), name: 'a.png', space: 'blog' })
  FakeXhr.last.respond(401, { error: 'A different user is signed in.', code: 'user_changed' })
  await expect(sent).rejects.toBeInstanceOf(UserChangedError)
  expect(told).toHaveBeenCalledWith('POST', '/media')
  stop()
})
