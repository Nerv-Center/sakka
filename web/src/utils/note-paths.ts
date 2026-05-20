const e = encodeURIComponent

/** URL to the editor for a specific note, with all segments URI-encoded. */
export function noteRoute(space: string, category: string, slug: string): string {
  return `/write/${e(space)}/${e(category)}/${e(slug)}`
}
