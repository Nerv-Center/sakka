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

export function rememberMediaUrls(files: readonly ListedFile[]) {
  const next = new Map(listed.value)
  for (const file of files) next.set(file.name, file.url)
  listed.value = next
}

/** Reads the media list again after a picture did not load: its file is on S3, or its signed address has expired. */
export async function reloadMediaUrls(): Promise<void> {
  if (loading || Date.now() - loadedAt < RELOAD_AFTER_MS) return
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
