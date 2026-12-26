import { vi } from 'vitest'
import { MAX_MEDIA_FILE_BYTES } from './media-upload'
import type { MediaEntry } from './types'

/** Files that say how large they are without having that many bytes. */
export function filesOf(sizes: Record<string, number>): FileList {
  const files = Object.entries(sizes).map(([name, size]) => {
    const file = new File(['a'], name)
    Object.defineProperty(file, 'size', { value: size })
    return file
  })
  return Object.assign(files, { item: (index: number) => files[index] ?? null }) as unknown as FileList
}

/** Three files that are sent in two requests: `first.png`, then `second.png` and `third.png`. */
export function filesForTwoRequests(): FileList {
  return filesOf({ 'first.png': MAX_MEDIA_FILE_BYTES, 'second.png': 1, 'third.png': 1 })
}

/** The server stores the files of the first request as `entries` and answers the second one with an error. */
export function refuseSecondUpload(entries: MediaEntry[], message: string, status: number) {
  const fetch = vi.fn()
    .mockResolvedValueOnce(new Response(JSON.stringify(entries)))
    .mockResolvedValueOnce(new Response(JSON.stringify({ error: message }), { status }))
  vi.stubGlobal('fetch', fetch)
  return fetch
}
