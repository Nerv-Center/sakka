/** Strip the /media/ prefix so #media() receives a bare filename.
 *  The media panel emits full URL paths (/media/photo.jpg) but #media()
 *  prepends the media base internally — passing the full path would
 *  produce double paths (/media//media/photo.jpg). */
export function mediaFilename(url: string): string {
  return url.replace(/^\/media\//, '')
}

/** The address to store for a library file. It names the file only, so it stays right when the file moves to another storage, and a signed address, which expires, is never stored. */
export function mediaAddress(name: string): string {
  return `/media/${name}`
}

/** The library file a stored value names, bare or as `/media/<name>`; `null` for any other address. */
export function storedMediaName(value: string): string | null {
  const name = value.replace(/^\/?media\//, '')
  return !name || /^(https?:|\/)/i.test(name) ? null : name
}
