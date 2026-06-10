/**
 * Reconstruct the displayable URL for a stored cover value.
 *
 * Storage format changed during the editor Phase 3 work:
 *   - New posts store the full URL/path emitted by the media picker
 *     (e.g. "/media/example/photo.jpg" or "https://cdn.example.com/foo.jpg")
 *   - Older posts (pre-Phase-3) stored just the basename (e.g. "photo.jpg"),
 *     which fails for space-scoped media. We stay backwards-compatible by
 *     detecting whether the stored value already looks like a URL/path
 *     (starts with "/" or "http(s):") and prefixing "/media/" otherwise.
 *
 * This regression is locked in by web/src/editor/coverUrl.test.ts.
 */
export function reconstructCoverUrl(cover: string | null | undefined): string | null {
  if (!cover) return null
  return /^(https?:|\/)/.test(cover) ? cover : `/media/${cover}`
}

/** Derive a human-readable basename from a stored cover value (last path segment). */
export function coverBasename(cover: string | null | undefined): string {
  if (!cover) return ''
  const parts = cover.split('/')
  return parts[parts.length - 1] ?? ''
}
