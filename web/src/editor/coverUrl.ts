/** Derive a human-readable basename from a stored cover value (last path segment). */
export function coverBasename(cover: string | null | undefined): string {
  if (!cover) return ''
  const parts = cover.split('/')
  return parts[parts.length - 1] ?? ''
}
