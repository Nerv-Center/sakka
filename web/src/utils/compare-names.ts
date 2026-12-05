/**
 * Orders named items by name in the given language, with the collator's
 * default options as the Spaces list's `localeCompare` uses them. The slug
 * breaks ties so the order is stable. The space rail and the location
 * filter both use it, so a space keeps the same place in each.
 */
export function compareNames(locale?: string): (a: { name: string; slug: string }, b: { name: string; slug: string }) => number {
  const collator = new Intl.Collator(locale)
  return (a, b) => collator.compare(a.name, b.name) || (a.slug < b.slug ? -1 : a.slug > b.slug ? 1 : 0)
}
