// The media library's alt text and caption for an image placement: read fresh when an image is inserted,
// and the alt text cached for the session to show as the placeholder of an empty alt text field.
import { reactive, ref, watch, type Ref } from 'vue'
import { getMediaMetadata } from '@/api/media-metadata'

/** The library's alt text and caption of one file; an unset value is an empty string. */
export type LibraryDetails = { alt: string; caption: string }

/** The library file a placement's source names, or `''` for an empty source and for an `http://` or `https://` URL. */
export function libraryFilename(src: string): string {
  if (!src || /^https?:\/\//i.test(src)) return ''
  return src.replace(/^\/?media\//, '')
}

/** The library's alt text and caption as they are now, an unset value as an empty string; `null` when the request failed. */
export async function libraryDetails(filename: string): Promise<LibraryDetails | null> {
  try {
    const metadata = await getMediaMetadata(filename)
    return { alt: metadata.alt_text ?? '', caption: metadata.caption ?? '' }
  } catch {
    return null
  }
}

// One successful request per file name for the session; a failed one is asked again on the next use.
const altCache = new Map<string, Promise<string | null>>()
// The alt texts read or saved so far, shared so that a saved text reaches every placeholder showing the file.
const knownAlt = reactive(new Map<string, string>())
function libraryAlt(filename: string): Promise<string | null> {
  let alt = altCache.get(filename)
  if (!alt) {
    const request: Promise<string | null> = libraryDetails(filename).then(details => {
      if (!details) {
        if (altCache.get(filename) === request) altCache.delete(filename)
        return null
      }
      // A text saved while the request ran is newer than the one it read.
      if (altCache.get(filename) !== request) return knownAlt.get(filename) ?? details.alt
      knownAlt.set(filename, details.alt)
      return details.alt
    })
    alt = request
    altCache.set(filename, request)
  }
  return alt
}

/** Replaces the cached alt text of a file after it was saved, so placeholders show it without a reload. */
export function rememberLibraryAlt(filename: string, altText: string | null): void {
  const text = altText ?? ''
  altCache.set(filename, Promise.resolve(text))
  knownAlt.set(filename, text)
}

/** The library's alt text of the file `src` names; `''` until it has loaded, and when the library has none. */
export function useLibraryAlt(src: Ref<string>): Ref<string> {
  const alt = ref('')
  watch(src, value => {
    const filename = libraryFilename(value)
    alt.value = ''
    if (!filename) return
    void libraryAlt(filename).then(text => { if (text !== null && libraryFilename(src.value) === filename) alt.value = text })
  }, { immediate: true })
  watch(() => knownAlt.get(libraryFilename(src.value)), text => { if (text !== undefined) alt.value = text })
  return alt
}

/** `useLibraryAlt` for a list of placements: the returned function gives the library's alt text of any source. */
export function useLibraryAltLookup(): (src: string) => string {
  const requested = new Set<string>()
  return src => {
    const filename = libraryFilename(src)
    if (!filename) return ''
    // Requested from render, so the map changes only after the request settles.
    if (!requested.has(filename)) {
      requested.add(filename)
      // A failed request is asked again the next time the source is rendered.
      void libraryAlt(filename).then(text => { if (text === null) requested.delete(filename) })
    }
    return knownAlt.get(filename) ?? ''
  }
}
