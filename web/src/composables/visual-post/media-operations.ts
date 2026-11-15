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

/**
 * Media for a blog post: the space's library, listed once and shared by every view.
 * Library names are the stored file names, which `#media` resolves against the site's media base.
 * `namePrefix` is the prefix new uploads get in the library.
 */
export function createPostMediaOperations(options: { space: string; namePrefix: () => string }): EditorMediaOperations {
  let loading: Promise<Library> | undefined
  function library(): Promise<Library> {
    loading ??= listSpaceMedia(options.space).then(
      entries => ({ complete: entries.length < SPACE_MEDIA_LIST_LIMIT,
        items: entries.flatMap(entry => { const kind = kindOf(entry); return kind ? [{ name: entry.filename, url: entry.url, size: entry.size, kind }] : [] }) }),
      error => { loading = undefined; throw error })
    return loading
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
  }
}
