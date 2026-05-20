import { noteRoute } from './note-paths'

/**
 * Resolve a wikilink slug to a router path using the slug→info map.
 *
 * Returns null if the slug is unknown (caller should silently no-op
 * or trigger the create-new flow).
 */
export function resolveJump(
  spaceSlug: string,
  targetSlug: string,
  slugMap: Map<string, { category_slug: string }>,
): string | null {
  const target = slugMap.get(targetSlug)
  if (!target) return null
  return noteRoute(spaceSlug, target.category_slug, targetSlug)
}
