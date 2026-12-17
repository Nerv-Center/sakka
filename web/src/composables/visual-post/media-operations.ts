import { getUploadUsage, listSpaceMedia } from '../../api/media'
import { getMediaMetadata } from '../../api/media-metadata'
import { usageFigure } from '../../components/media/upload-usage'
import { MAX_MEDIA_FILE_BYTES, NetworkError, uploadMediaFile } from '../../api/media-upload'
import { HttpError, SignedOutError, UserChangedError } from '../../api/http-error'
import { MediaUploadError, type EditorMediaOperations, type MediaItem, type MediaKind, type MediaUpload } from '../../editor/visual/editor-host'
import { MEDIA_TYPE_EXTENSIONS, UPLOAD_EXTENSIONS, VIDEO_EXTENSIONS } from '../../utils/media-extensions'
import { byteSize } from '../../editor/visual/raw-text'
import type { Gate } from './session-gate'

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
/** The longest file name the server stores, in UTF-8 bytes. */
const MAX_NAME_BYTES = 255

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

/** A name's extension, lowercased, without the dot. */
function nameExtension(name: string): string | undefined {
  const dot = name.lastIndexOf('.')
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : undefined
}

/** The name's own extension, when an upload accepts it. */
function acceptedExtension(name: string): string {
  const extension = nameExtension(name)
  if (extension && UPLOAD_EXTENSIONS.includes(extension)) return extension
  throw new MediaUploadError('unsupported_type')
}

/** Extensions that name the same type: `jpg` and `jpeg`, `ogv` and `ogg`. */
const typeOfExtension = (extension: string) => extension === 'jpeg' ? 'jpg' : extension === 'ogg' ? 'ogv' : extension
const sameExtension = (a: string, b: string) => typeOfExtension(a) === typeOfExtension(b)

/** A given name without leading and trailing dots, or undefined when that leaves no name before an extension (`''`, `.png`). */
function cleanName(name: string): string | undefined {
  const trimmed = name.replace(/\.+$/, ''), dot = trimmed.lastIndexOf('.')
  if (trimmed === '' || (dot >= 0 && trimmed.slice(0, dot).replace(/^\.+/, '') === '')) return undefined
  return trimmed.replace(/^\.+/, '')
}

/**
 * A given name with the extension of the file's type, since the server refuses content that does not match its extension.
 * Browsers put a copied web image on the clipboard as PNG even when its address ends in `.jpg`.
 */
function namedForType(file: File, name: string): string {
  const typed = MEDIA_TYPE_EXTENSIONS.get(file.type)
  if (!typed) { acceptedExtension(name); return name }
  const own = nameExtension(name)
  // Text after a dot that is not a media extension is part of the name (`Screenshot 2026.11.15`).
  if (own === undefined || !UPLOAD_EXTENSIONS.includes(own)) return `${name}.${typed}`
  return sameExtension(own, typed) ? name : `${name.slice(0, name.length - own.length)}${typed}`
}

/** A post address as a file stem the server accepts: lowercase ASCII letters, digits and single dashes, at most 100 characters. */
function fileStem(prefix: string): string {
  const stem = prefix.toLowerCase().normalize('NFKD').replace(/[\u0300-\u036f]/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '')
    .slice(0, 100).replace(/-+$/, '')
  return stem || 'image'
}

function uploadError(error: unknown): MediaUploadError {
  if (error instanceof MediaUploadError) return error
  if (error instanceof UserChangedError) return new MediaUploadError('user_changed')
  if (error instanceof SignedOutError) return new MediaUploadError('signed_out')
  if (error instanceof HttpError) {
    if (error.status === 504) return new MediaUploadError('timed_out')
    if (error.status === 413) return new MediaUploadError('too_large')
    if (error.status === 409) return new MediaUploadError('name_taken')
    if (error.status === 415) return new MediaUploadError('unsupported_type')
    if (error.status === 507) return new MediaUploadError('over_limit', error.message)
    return new MediaUploadError('server', error.message)
  }
  if (error instanceof NetworkError) return new MediaUploadError('no_response')
  return new MediaUploadError('server')
}

/**
 * Media for a blog post: the space's library, listed once and shared by every view.
 * Library names are the stored file names, which `#media` resolves against the site's media base.
 * `namePrefix` is the post's slug; uploads without a name are named after it. Every request passes `gate`.
 */
export function createPostMediaOperations(options: { space: string; namePrefix: () => string; gate: Gate }): EditorMediaOperations {
  const gate = options.gate
  let loading: Promise<Library> | undefined
  function library(): Promise<Library> {
    loading ??= gate(() => listSpaceMedia(options.space)).then(
      entries => ({ complete: entries.length < SPACE_MEDIA_LIST_LIMIT,
        items: entries.flatMap(entry => { const kind = kindOf(entry.filename, entry.content_type); return kind ? [{ name: entry.filename, url: entry.url, size: entry.size, kind }] : [] }) }),
      error => { loading = undefined; throw error })
    return loading
  }
  // The server stores uploads under the space's folder; names inside it are compared without the folder.
  const folder = `${options.space}/`
  // Names sent by uploads still in flight, so overlapping uploads choose different ones.
  const sending: string[] = []
  /** The space's library for naming an upload; a network failure while it loads is a NetworkError. */
  async function namingLibrary(signal?: AbortSignal): Promise<Library> {
    try { return await abortable(library(), signal) } catch (error) {
      if (signal?.aborted) throw error
      throw error instanceof TypeError ? new NetworkError() : error
    }
  }
  function takenNames({ items }: Library): Set<string> {
    return new Set([...items.filter(item => item.name.startsWith(folder)).map(item => item.name.slice(folder.length)), ...sending])
  }
  async function uploadUnmapped(request: MediaUpload, signal?: AbortSignal): Promise<MediaItem> {
    // A server that stops reading a large body can reach the browser as a network error, so the size is checked here first.
    if (request.file.size > MAX_MEDIA_FILE_BYTES) throw new MediaUploadError('too_large')
    const given = request.name === undefined ? undefined : cleanName(request.name)
    // A given name too long to store once it has its type's extension is named after the post instead.
    const typed = given === undefined ? undefined : namedForType(request.file, given)
    let name: string
    if (typed !== undefined && byteSize(typed) <= MAX_NAME_BYTES) name = typed
    else {
      const extension = MEDIA_TYPE_EXTENSIONS.get(request.file.type) ?? acceptedExtension(request.file.name)
      const loaded = await namingLibrary(signal)
      // No await from here until the name is in `sending`, so uploads started together choose different names.
      name = nextMediaName(fileStem(options.namePrefix()), extension, takenNames(loaded))
    }
    sending.push(name)
    try {
      const entry = await gate(() => uploadMediaFile({ file: request.file, name, space: options.space, onProgress: request.onProgress }, signal))
      const item: MediaItem = { name: entry.name, url: entry.url, size: entry.size, kind: kindOf(entry.name, request.file.type) ?? 'image' }
      // Added once the list has loaded, before any later read of it.
      void loading?.then(({ items }) => { const index = items.findIndex(existing => existing.name === item.name); if (index >= 0) items[index] = item; else items.push(item) }, () => {})
      return item
    } finally { sending.splice(sending.indexOf(name), 1) }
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
      try { return await uploadUnmapped(request, signal) } catch (error) {
        // A cancel stays distinguishable from a failure.
        if (signal?.aborted) throw error
        throw uploadError(error)
      }
    },
    async details(name, signal) {
      const metadata = await abortable(gate(() => getMediaMetadata(name)), signal)
      return { alt: metadata.alt_text ?? '', caption: metadata.caption ?? '' }
    },
    async uploadUsage(signal) {
      return usageFigure(await abortable(gate(() => getUploadUsage()), signal)) ?? undefined
    },
  }
}
