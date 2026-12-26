// Addresses for showing library files in the admin. A stored value names the file only, and `/media/<name>` does not
// serve a file on S3, so pictures use the address the server listed for the file: signed for a private file on S3.
import { shallowRef } from 'vue'
import { listMedia } from '@/api/media'
import type { MediaEntry } from '@/api/types'
import { mediaAddress, storedMediaName } from '@/utils/mediaPath'

type ListedFile = Pick<MediaEntry, 'name' | 'url'>

/** The shortest time between two readings of the media list, so a file that does not load cannot repeat them. */
const RELOAD_AFTER_MS = 30_000

const listed = shallowRef<ReadonlyMap<string, string>>(new Map())
let loading = false
let loadedAt = -Infinity
/** Pictures that failed soon after a reading and already had, or are waiting for, one more. */
const waited = new Set<string>()
let timer: ReturnType<typeof setTimeout> | undefined

export function rememberMediaUrls(files: readonly ListedFile[]) {
  const next = new Map(listed.value)
  for (const file of files) next.set(file.name, file.url)
  listed.value = next
}

async function readMediaList() {
  clearTimeout(timer)
  timer = undefined
  loading = true
  try {
    rememberMediaUrls(await listMedia())
  } catch (error) {
    console.warn('Could not read the media list:', error)
  } finally {
    loading = false
    loadedAt = Date.now()
  }
}

/**
 * Reads the media list again after the picture `src` did not load: its file is on S3, or its signed address has
 * expired. Within the shortest time between two readings it waits for the end of that time, once for each picture, so a
 * file that never loads does not keep reading the list.
 */
export async function reloadMediaUrls(src: string): Promise<void> {
  if (loading) return
  const wait = loadedAt + RELOAD_AFTER_MS - Date.now()
  if (wait <= 0) {
    waited.clear()
    await readMediaList()
  } else if (!waited.has(src)) {
    waited.add(src)
    timer ??= setTimeout(() => void readMediaList(), wait)
  }
}

/** The address that shows a stored media value in the browser. Reactive. Never store the result. */
export function mediaDisplayUrl(value: string): string {
  const name = storedMediaName(value)
  return name === null ? value : listed.value.get(name) ?? mediaAddress(name)
}

/**
 * The address of a stored media value for a theme's stylesheet, where a page's media addresses are not corrected: a
 * public file keeps the address of its storage, and a private one gets `/media/<name>`, never its signed address.
 */
export function mediaStylesheetUrl(value: string): string {
  const url = mediaDisplayUrl(value)
  return /[?&]X-Amz-Signature=/i.test(url) ? value : url
}
