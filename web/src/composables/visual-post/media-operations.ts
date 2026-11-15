import { listSpaceMedia } from '../../api/media'
import { MAX_MEDIA_FILE_BYTES, uploadMediaFile } from '../../api/media-upload'
import { HttpError, SignedOutError } from '../../api/http-error'
import { MediaUploadError, type EditorMediaOperations, type MediaItem, type MediaKind, type MediaUpload } from '../../editor/visual/editor-host'
import { MEDIA_TYPE_EXTENSIONS, UPLOAD_EXTENSIONS, VIDEO_EXTENSIONS } from '../../utils/media-extensions'

function kindOf(name: string, contentType: string): MediaKind | undefined {
  if (contentType.startsWith('video/') || VIDEO_EXTENSIONS.some(extension => name.toLowerCase().endsWith(extension))) return 'video'
  if (contentType.startsWith('image/')) return 'image'
  return undefined
}

/**
 * The most files one space listing returns: `list_in_space` clamps its limit to 500
 * (engine/crates/sakka-db/src/media/listing.rs) and the space media handler asks for 500
 * (engine/src/api/media/listing.rs). A name missing from a full listing may still exist.
 */
const SPACE_MEDIA_LIST_LIMIT = 500

type Library = { items: MediaItem[]; complete: boolean }

function abortable<T>(promise: Promise<T>, signal?: AbortSignal): Promise<T> {
  if (!signal) return promise
  if (signal.aborted) return Promise.reject(signal.reason)
  return new Promise<T>((resolve, reject) => {
    const abort = () => reject(signal.reason)
    signal.addEventListener('abort', abort, { once: true })
    promise.then(value => { signal.removeEventListener('abort', abort); resolve(value) }, error => { signal.removeEventListener('abort', abort); reject(error) })
  })
}

/** `${base}-${n}.${extension}` with the smallest `n >= 1` that is not in `taken`, compared case-insensitively. */
export function nextMediaName(base: string, extension: string, taken: ReadonlySet<string>): string {
  const lower = new Set([...taken].map(name => name.toLowerCase()))
  for (let n = 1; ; n++) {
    const name = `${base}-${n}.${extension}`
    if (!lower.has(name.toLowerCase())) return name
  }
}

/** The stored extension for a file: from its content type, else from the name it is sent under. */
function uploadExtension(file: File, name: string): string {
  const fromType = MEDIA_TYPE_EXTENSIONS.get(file.type)
  if (fromType) return fromType
  const dot = name.lastIndexOf('.'), fromName = dot > 0 ? name.slice(dot + 1).toLowerCase() : ''
  if (UPLOAD_EXTENSIONS.includes(fromName)) return fromName
  throw new MediaUploadError('unsupported_type')
}

function uploadError(error: unknown): MediaUploadError {
  if (error instanceof MediaUploadError) return error
  if (error instanceof SignedOutError) return new MediaUploadError('signed_out')
  if (error instanceof HttpError) {
    if (error.status === 413) return new MediaUploadError('too_large')
    if (error.status === 409) return new MediaUploadError('name_taken')
    if (error.status === 415) return new MediaUploadError('unsupported_type')
    return new MediaUploadError('server', error.message)
  }
  if (error instanceof TypeError) return new MediaUploadError('no_response')
  return new MediaUploadError('server')
}

/**
 * Media for a blog post: the space's library, listed once and shared by every view.
 * Library names are the stored file names, which `#media` resolves against the site's media base.
 * `namePrefix` is the post's slug; uploads without a name are named after it.
 */
export function createPostMediaOperations(options: { space: string; namePrefix: () => string }): EditorMediaOperations {
  let loading: Promise<Library> | undefined
  function library(): Promise<Library> {
    loading ??= listSpaceMedia(options.space).then(
      entries => ({ complete: entries.length < SPACE_MEDIA_LIST_LIMIT,
        items: entries.flatMap(entry => { const kind = kindOf(entry.filename, entry.content_type); return kind ? [{ name: entry.filename, url: entry.url, size: entry.size, kind }] : [] }) }),
      error => { loading = undefined; throw error })
    return loading
  }
  // The server stores uploads under the space's folder; names inside it are compared without the folder.
  const folder = `${options.space}/`
  async function takenNames(signal?: AbortSignal): Promise<Set<string>> {
    const { items } = await abortable(library(), signal)
    return new Set(items.filter(item => item.name.startsWith(folder)).map(item => item.name.slice(folder.length)))
  }
  async function upload(request: MediaUpload, signal?: AbortSignal): Promise<MediaItem> {
    // A server that stops reading a large body can reach the browser as a network error, so the size is checked here first.
    if (request.file.size > MAX_MEDIA_FILE_BYTES) throw new MediaUploadError('too_large')
    const extension = uploadExtension(request.file, request.name ?? request.file.name)
    const name = request.name ?? nextMediaName(options.namePrefix() || 'image', extension, await takenNames(signal))
    const entry = await uploadMediaFile({ file: request.file, name, space: options.space, onProgress: request.onProgress }, signal)
    const item: MediaItem = { name: entry.name, url: entry.url, size: entry.size, kind: kindOf(entry.name, request.file.type) ?? 'image' }
    // Added once the list has loaded, before any later read of it.
    void loading?.then(({ items }) => { const index = items.findIndex(existing => existing.name === item.name); if (index >= 0) items[index] = item; else items.push(item) }, () => {})
    return item
  }
  return {
    async list(kind, signal) { return (await abortable(library(), signal)).items.filter(item => item.kind === kind) },
    async resolve(name, signal) {
      if (name.startsWith('https://')) return name
      // The view never loads plain http.
      if (name.startsWith('http://')) throw new Error('http sources are not loaded')
      const { items, complete } = await abortable(library(), signal), found = items.find(item => item.name === name)
      if (!found && !complete) throw new Error(`not in the first ${SPACE_MEDIA_LIST_LIMIT} files`)
      return found?.url
    },
    async upload(request, signal) {
      try { return await upload(request, signal) } catch (error) {
        // A cancel stays distinguishable from a failure.
        if (signal?.aborted) throw error
        throw uploadError(error)
      }
    },
  }
}
