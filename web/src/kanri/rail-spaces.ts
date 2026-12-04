/**
 * Which spaces get a tile in the shell rail.
 *
 * Tiles follow the Spaces list order (by name in the UI language) and never
 * move when the current space changes. A current space outside the first
 * `size` takes the last tile while it is open. Pure: no Vue, no i18n.
 */
export function railSpaces(
  all: { slug: string; name: string }[],
  current: string | null,
  size: number,
  locale?: string,
): string[] {
  if (size <= 0) return []
  const collator = new Intl.Collator(locale)
  const sorted = [...all]
    .sort((a, b) => collator.compare(a.name, b.name) || (a.slug < b.slug ? -1 : a.slug > b.slug ? 1 : 0))
    .map(space => space.slug)
  const shown = sorted.slice(0, size)
  if (current && !shown.includes(current) && sorted.includes(current)) shown[shown.length - 1] = current
  return shown
}
