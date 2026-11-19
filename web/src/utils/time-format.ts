/** Dates and times as the post page shows them. A number is Unix seconds, a string any date `Date` parses. */
const toDate = (value: number | string) => new Date(typeof value === 'number' ? value * 1000 : value)

export function formatDateTime(value: number | string, locale?: string): string {
  return new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' }).format(toDate(value))
}
export function formatDate(value: number | string, locale?: string): string {
  return new Intl.DateTimeFormat(locale, { day: 'numeric', month: 'short', year: 'numeric' }).format(toDate(value))
}
export function formatTime(value: number | string, locale?: string): string {
  return new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit' }).format(toDate(value))
}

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
