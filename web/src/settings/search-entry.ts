export interface SettingsSearchEntry {
  /** Matches a `data-setting-id` in the content pane, for scroll-to + highlight. */
  id: string
  /** The rail section that hosts this setting. */
  sectionId: string
  /** Human-readable section name for display and search matching; falls back to `sectionId` when omitted. */
  sectionLabel?: string
  label: string
  description?: string
  /** Extra search terms not visible in the label/description. */
  keywords?: string[]
  /** Short value-shape hint shown on the result row, e.g. "10–24 px" / "on / off" / "choice". */
  typeChip?: string
  /** When set, the page's jump handler navigates here instead of scrolling — for settings whose control lives outside the shell. */
  route?: string
}

/** True when `query` (already trimmed and lower-cased) appears in the entry's label, description, keywords or section name. */
export function entryMatches(entry: SettingsSearchEntry, query: string): boolean {
  const haystack = [entry.label, entry.description ?? '', ...(entry.keywords ?? []), entry.sectionLabel ?? entry.sectionId]
    .join(' ')
    .toLowerCase()
  return haystack.includes(query)
}
