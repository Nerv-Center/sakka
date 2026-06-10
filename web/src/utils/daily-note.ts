/**
 * Daily-note utilities.
 *
 * Convention:
 *   - Slug  : YYYY-MM-DD  (local date, NOT UTC — daily notes reflect the user's day)
 *   - Category slug: "daily"
 *   - Title : "Month DD, YYYY"  e.g. "May 21, 2026"
 */

/** Returns today's date formatted as YYYY-MM-DD in local time. */
export function todayDateSlug(): string {
  const d = new Date()
  const y = d.getFullYear()
  const m = String(d.getMonth() + 1).padStart(2, '0')
  const day = String(d.getDate()).padStart(2, '0')
  return `${y}-${m}-${day}`
}

const MONTH_NAMES = [
  'January', 'February', 'March', 'April', 'May', 'June',
  'July', 'August', 'September', 'October', 'November', 'December',
]

/**
 * Formats a YYYY-MM-DD slug into a human-readable title.
 * Returns null if the slug does not match the daily-note pattern.
 *
 * "2026-05-21" → "May 21, 2026"
 */
export function formatDateTitle(slug: string): string | null {
  if (!isDailyNoteSlug(slug)) return null
  const parts = slug.split('-')
  const yearStr = parts[0]!
  const monthStr = parts[1]!
  const dayStr = parts[2]!
  const year = parseInt(yearStr, 10)
  const month = parseInt(monthStr, 10)  // 1-based
  const day = parseInt(dayStr, 10)
  if (isNaN(year) || isNaN(month) || isNaN(day)) return null
  if (month < 1 || month > 12) return null
  return `${MONTH_NAMES[month - 1]} ${day}, ${year}`
}

/** Returns true when the slug matches YYYY-MM-DD. */
export function isDailyNoteSlug(slug: string): boolean {
  return /^\d{4}-\d{2}-\d{2}$/.test(slug)
}
