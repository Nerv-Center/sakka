/** Strip the /media/ prefix so #media() receives a bare filename.
 *  The media panel emits full URL paths (/media/photo.jpg) but #media()
 *  prepends the media base internally — passing the full path would
 *  produce double paths (/media//media/photo.jpg). */
export function mediaFilename(url: string): string {
  return url.replace(/^\/media\//, '')
}
