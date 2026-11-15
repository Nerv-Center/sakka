import { listSpaceMedia } from '../../api/media'
import type { SpaceMediaEntry } from '../../api/types'
import type { EditorMediaOperations, MediaItem, MediaKind } from '../../editor/visual/editor-host'

/** The extensions `sakka.typ` draws as a video, whatever the stored content type says. */
const VIDEO_EXTENSIONS = ['.mp4', '.webm', '.mov', '.ogg', '.ogv']

function kindOf(entry: SpaceMediaEntry): MediaKind | undefined {
  if (entry.content_type.startsWith('video/') || VIDEO_EXTENSIONS.some(extension => entry.filename.toLowerCase().endsWith(extension))) return 'video'
  if (entry.content_type.startsWith('image/')) return 'image'
  return undefined
}

function abortable<T>(promise: Promise<T>, signal?: AbortSignal): Promise<T> {
  if (!signal) return promise
  if (signal.aborted) return Promise.reject(signal.reason)
  return new Promise<T>((resolve, reject) => {
    const abort = () => reject(signal.reason)
    signal.addEventListener('abort', abort, { once: true })
    promise.then(value => { signal.removeEventListener('abort', abort); resolve(value) }, error => { signal.removeEventListener('abort', abort); reject(error) })
  })
}

/**
 * Media for a blog post: the space's library, listed once and shared by every view.
 * Library names are the stored file names, which `#media` resolves against the site's media base.
 * `namePrefix` is the prefix new uploads get in the library.
 */
export function createPostMediaOperations(options: { space: string; namePrefix: () => string }): EditorMediaOperations {
  let loading: Promise<MediaItem[]> | undefined
  function library(): Promise<MediaItem[]> {
    loading ??= listSpaceMedia(options.space).then(
      entries => entries.flatMap(entry => { const kind = kindOf(entry); return kind ? [{ name: entry.filename, url: entry.url, size: entry.size, kind }] : [] }),
      error => { loading = undefined; throw error })
    return loading
  }
  return {
    async list(kind, signal) { return (await abortable(library(), signal)).filter(item => item.kind === kind) },
    async resolve(name, signal) {
      if (name.startsWith('https://')) return name
      if (name.startsWith('http://')) return undefined
      return (await abortable(library(), signal)).find(item => item.name === name)?.url
    },
  }
}
