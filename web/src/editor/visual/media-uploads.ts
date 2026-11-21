// Files dropped or pasted into the writing view: which ones are taken, the names they upload under,
// and the queue that uploads them one at a time and inserts each as a media block once it is stored.
// The queue writes nothing to the source until an upload has finished; it only follows the source's
// changes so each file still lands where it was dropped.
import { MEDIA_TYPE_EXTENSIONS, UPLOAD_EXTENSIONS } from '../../utils/media-extensions'
import { MediaUploadError, type EditorMediaOperations, type MediaItem } from './editor-host'
import { byteSize, isBlankByte } from './raw-text'
import { overPasteLimit } from './clipboard-content'
import type { SourceSession } from './document-types'
import type { Projection, ProjectionNode, RawEdit } from './types'

/**
 * One dropped or pasted file. `at` is the raw byte offset it goes to. `status` is `uploading` from the
 * moment it is added until it is inserted, including while it waits in the queue or for the view.
 */
export type UploadSlot = { id: string; file: File; name?: string; at: number; status: 'uploading' | 'failed'; loaded: number; total: number; error?: MediaUploadError }
export type InsertResult = 'inserted' | 'retry' | 'refused'
export type UploadQueue = { add(files: readonly File[], at: number, names: readonly (string | undefined)[]): void; retry(id: string): void; remove(id: string): void; dispose(): void }

/** Clipboard names browsers give a copied picture; the copied page's image address names it better. */
const GENERIC_NAMES = ['image.png', 'image.jpg', 'image.jpeg', 'image.gif', 'image.webp']
/** Retries in a row for one insert the view is not ready for, before the slot is dropped. */
const MAX_RETRIES = 3
/** Addresses a copied picture can name it from. */
const NAMING_SCHEMES = ['http:', 'https:', 'file:']

/**
 * Maps a raw offset through one transaction's edits, given in the coordinates before it, ascending and
 * not overlapping. An edit before the offset shifts it; one covering it moves it to the edit's start.
 * An insertion exactly at the offset leaves it before the inserted text, or with `'after'` after it.
 */
export function mapRawOffset(at: number, edits: readonly RawEdit[], bias: 'before' | 'after' = 'before'): number {
  let shift = 0
  for (const edit of edits) {
    const { from, to } = edit.range
    if (to < at || (to === at && from < at)) { shift += byteSize(edit.insert) - (to - from); continue }
    if (from < at && at < to) return from + shift
    if (from === at && to === at && bias === 'after') return at + shift + byteSize(edit.insert)
    break
  }
  return at + shift
}

/** A blank line between blocks, which is never a block an upload goes before. */
export function isGapNode(node: ProjectionNode, raw: Uint8Array): boolean {
  if (node.kind === 'opaque' && node.reason === 'paragraph_separator') return true
  for (let offset = node.range.from; offset < node.range.to; offset++) if (!isBlankByte(raw[offset])) return false
  return true
}

/**
 * The index of the node a file dropped or pasted at raw offset `at` goes before: the first one that is not a gap
 * and starts at or after `at`, or `nodes.length` for the end. A point at or inside the `sakka.typ` import's own
 * block goes after the import, so the picture keeps that one import; a point above text that comes before the
 * import stays there, and the planner adds the import it needs. Both the insert and its placeholder use it.
 */
export function insertionBlock(projection: Projection, raw: Uint8Array, at: number): number {
  const block = (from: number) => projection.nodes.findIndex(node => node.range.from >= from && !isGapNode(node, raw))
  const imported = projection.sakkaImport?.range
  let index = block(at)
  if (imported && at <= imported.to && (index < 0 || projection.nodes[index]!.range.from >= imported.from)) index = block(imported.to)
  return index < 0 ? projection.nodes.length : index
}

/** Images and videos the library takes, by content type or by extension, in their order; the rest are skipped. */
export function uploadableFiles(files: readonly File[]): { accepted: File[]; skipped: File[] } {
  const accepted: File[] = [], skipped: File[] = []
  for (const file of files) {
    const dot = file.name.lastIndexOf('.'), extension = dot >= 0 ? file.name.slice(dot + 1).toLowerCase() : ''
    if (MEDIA_TYPE_EXTENSIONS.has(file.type) || UPLOAD_EXTENSIONS.includes(extension)) accepted.push(file)
    else skipped.push(file)
  }
  return { accepted, skipped }
}

/**
 * The name each file uploads under. A dropped file keeps its own. A pasted file keeps it unless the
 * browser gave it a generic `image.*` name: then the copied image's address names it, and without one
 * the name is left for the host to choose.
 */
export function uploadNames(files: readonly File[], clipboardHtml: string | undefined, source: 'drop' | 'paste'): (string | undefined)[] {
  return files.map(file => {
    if (source === 'drop' || !GENERIC_NAMES.includes(file.name.toLowerCase())) return file.name || undefined
    return addressName(clipboardHtml, file.name)
  })
}

/** The last path segment of the first `<img src>` in `html`, with `fileName`'s extension when it has none. */
function addressName(html: string | undefined, fileName: string): string | undefined {
  if (!html || overPasteLimit(html)) return undefined
  const src = new DOMParser().parseFromString(html, 'text/html').querySelector('img')?.getAttribute('src')
  if (!src) return undefined
  let url: URL
  try { url = new URL(src) } catch { return undefined }
  if (!NAMING_SCHEMES.includes(url.protocol)) return undefined
  const segment = url.pathname.slice(url.pathname.lastIndexOf('/') + 1)
  if (!segment) return undefined
  let name: string
  try { name = decodeURIComponent(segment) } catch { name = segment }
  const dot = fileName.lastIndexOf('.')
  if (name.lastIndexOf('.') <= 0 && dot > 0) name = `${name}${fileName.slice(dot)}`
  return storable(name) ? name : undefined
}
/**
 * Whether the server would store a file under `name`: no path, control characters or `..`. The host checks
 * the length of the name it forms from it.
 */
function storable(name: string): boolean {
  // eslint-disable-next-line no-control-regex
  return !!name && !/[/\\\u0000-\u001f\u007f-\u009f]/.test(name) && !name.includes('..')
}

type Entry = UploadSlot & { state: 'waiting' | 'running' | 'failed'; controller?: AbortController }

/**
 * Uploads files one at a time in the order they were added, and inserts each through `insert` once it is
 * stored. Before each insert it waits for `current()`. An insert the view is not ready for (`'retry'`)
 * waits again, at most three times in a row; a refused one drops the slot, and the file stays in the library.
 * Every slot's offset follows every change to the session, undo and redo included.
 */
export function createUploadQueue(options: {
  session: SourceSession; media: EditorMediaOperations; current(): Promise<void>
  insert(item: MediaItem, at: number): InsertResult; onChange(slots: readonly UploadSlot[]): void
  /** A stored file that could not be added to the post, by the name its placeholder showed. */
  onNotInserted?(name: string): void
}): UploadQueue {
  let entries: Entry[] = [], disposed = false, inserting = false, sequence = 0
  const changed = () => { if (!disposed) options.onChange(entries.map(({ state: _state, controller: _controller, ...slot }) => ({ ...slot }))) }
  const unsubscribe = options.session.subscribe(change => {
    if (!entries.length) return
    // The queue's own insert puts the next file of the same drop after the one it inserts.
    const bias = inserting ? 'after' : 'before'
    for (const entry of entries) entry.at = mapRawOffset(entry.at, change.edits, bias)
    changed()
  })
  const live = (entry: Entry) => !disposed && entries.includes(entry)

  async function run(entry: Entry): Promise<void> {
    const controller = new AbortController()
    entry.state = 'running'; entry.controller = controller
    let item: MediaItem
    try {
      item = await options.media.upload({ file: entry.file, ...(entry.name === undefined ? {} : { name: entry.name }), onProgress(loaded, total) {
        if (!live(entry) || entry.controller !== controller) return
        entry.loaded = loaded; entry.total = total; changed()
      } }, controller.signal)
    } catch (error) {
      if (!live(entry) || controller.signal.aborted) return
      entry.state = 'failed'; entry.status = 'failed'; entry.controller = undefined
      entry.error = error instanceof MediaUploadError ? error : new MediaUploadError('server')
      changed(); next()
      return
    }
    if (!live(entry)) return
    entry.controller = undefined
    entry.total = Math.max(entry.total, entry.file.size); entry.loaded = entry.total
    changed()
    // `failed` when the insert or the wait for the view threw; `retry` when the retries ran out. The adapter reports a refusal itself.
    let outcome: InsertResult | 'failed' = 'failed'
    try {
      for (let retries = 0; ; retries++) {
        await options.current()
        if (!live(entry)) return
        inserting = true
        let result: InsertResult
        try { result = options.insert(item, entry.at) } finally { inserting = false }
        if (result === 'retry' && retries < MAX_RETRIES) continue
        outcome = result
        break
      }
    } catch (error) {
      console.error(error)
      if (!live(entry)) return
    }
    entries = entries.filter(value => value !== entry)
    if (outcome === 'retry' || outcome === 'failed') options.onNotInserted?.(entry.name ?? entry.file.name)
    changed(); next()
  }
  function next(): void {
    if (disposed || entries.some(entry => entry.state === 'running')) return
    const waiting = entries.find(entry => entry.state === 'waiting')
    if (waiting) void run(waiting)
  }
  return {
    add(files, at, names) {
      if (disposed) return
      for (const [index, file] of files.entries()) {
        const name = names[index]
        entries.push({ id: `upload-${++sequence}`, file, ...(name === undefined ? {} : { name }), at, status: 'uploading', loaded: 0, total: file.size, state: 'waiting' })
      }
      changed(); next()
    },
    retry(id) {
      const entry = entries.find(value => value.id === id)
      if (!entry || entry.state !== 'failed') return
      entry.state = 'waiting'; entry.status = 'uploading'; entry.loaded = 0; entry.total = entry.file.size; delete entry.error
      changed(); next()
    },
    remove(id) {
      const entry = entries.find(value => value.id === id)
      if (!entry) return
      entry.controller?.abort()
      entries = entries.filter(value => value !== entry)
      changed(); next()
    },
    dispose() {
      if (disposed) return
      disposed = true
      for (const entry of entries) entry.controller?.abort()
      entries = []
      unsubscribe()
    },
  }
}
