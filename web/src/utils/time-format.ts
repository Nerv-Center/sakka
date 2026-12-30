/** Dates and times as the post page shows them. A number is Unix seconds, a string any date `Date` parses. */
const toDate = (value: number | string) => new Date(typeof value === 'number' ? value * 1000 : value)

/**
 * Formats with one kept formatter for each language: making one takes many times longer than using it, and a long
 * list shows thousands of dates. The formatters run in UTC on the local day and time, so they follow a change of the
 * computer's time zone.
 */
function keptFormat(parts: Intl.DateTimeFormatOptions) {
  const kept = new Map<string | undefined, Intl.DateTimeFormat>()
  return (value: number | string, locale?: string): string => {
    let formatter = kept.get(locale)
    if (!formatter) kept.set(locale, formatter = new Intl.DateTimeFormat(locale, { ...parts, timeZone: 'UTC' }))
    const date = toDate(value)
    const local = new Date(0)
    // Date.UTC would read a year below 100 as 19xx.
    local.setUTCFullYear(date.getFullYear(), date.getMonth(), date.getDate())
    local.setUTCHours(date.getHours(), date.getMinutes())
    // Near either end of Date's range, reading the local time as UTC can overflow.
    if (Number.isNaN(local.getTime()) && Number.isFinite(date.getTime())) {
      return new Intl.DateTimeFormat(locale, parts).format(date)
    }
    return formatter.format(local)
  }
}

export const formatDateTime = keptFormat({ day: 'numeric', month: 'short', year: 'numeric', hour: 'numeric', minute: '2-digit' })
export const formatDate = keptFormat({ day: 'numeric', month: 'short', year: 'numeric' })
export const formatTime = keptFormat({ hour: 'numeric', minute: '2-digit' })

const MINUTE = 60, HOUR = 60 * MINUTE, DAY = 24 * HOUR, WEEK = 7 * DAY, MONTH = 30.44 * DAY, YEAR = 365.25 * DAY
/** The largest unit the distance reaches; each limit is where the next unit starts. */
const units: [Intl.RelativeTimeFormatUnit, number, number][] = [
  ['second', 1, MINUTE], ['minute', MINUTE, HOUR], ['hour', HOUR, DAY], ['day', DAY, WEEK], ['week', WEEK, MONTH], ['month', MONTH, YEAR], ['year', YEAR, Infinity],
]
/** How far `seconds` (Unix seconds) lies from `nowMs`, such as "2 minutes ago" or "yesterday". */
export function formatRelative(seconds: number, nowMs: number, locale?: string): string {
  const distance = seconds - nowMs / 1000
  const [unit, size] = units.find(([, , limit]) => Math.abs(distance) < limit)!
  return new Intl.RelativeTimeFormat(locale, { numeric: 'auto' }).format(Math.round(distance / size), unit)
}
