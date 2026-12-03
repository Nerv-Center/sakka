const SHAPE = /^(\d{4})-(\d{2})-(\d{2})[Tt ](\d{2}):(\d{2}):(\d{2})(?:\.(\d+))?(?:[Zz]|([-+−])(\d{2}):([0-5]\d))$/

function daysInMonth(year: number, month: number): number {
  if (month === 2) return (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0 ? 29 : 28
  return [4, 6, 9, 11].includes(month) ? 30 : 31
}

/**
 * The instant an RFC 3339 date-time names, in milliseconds since the Unix epoch, or null for text the server's parser
 * (`sakka_content::dates::parse_rfc3339`) refuses. It accepts `YYYY-MM-DD`, then `T`, `t` or a space, then `HH:MM:SS`
 * with second 60 allowed; an optional `.` and at least one digit; then `Z`, `z`, or `+`, `-` or U+2212 followed by
 * `HH:MM` under 24 hours, and nothing after. Second 60 counts as the start of the next minute, as the server compares
 * it.
 */
export function parseRfc3339(text: string): number | null {
  const match = SHAPE.exec(text)
  if (!match) return null
  const part = (group: number) => Number(match[group])
  const year = part(1), month = part(2), day = part(3), hour = part(4), minute = part(5), second = part(6)
  const [fraction, sign, offsetHours, offsetMinutes] = [match[7], match[8], match[9], match[10]]
  if (month < 1 || month > 12 || day < 1 || day > daysInMonth(year, month)) return null
  if (hour > 23 || minute > 59 || second > 60) return null
  if (offsetHours !== undefined && Number(offsetHours) > 23) return null
  const date = new Date(0)
  // setUTCFullYear keeps years 0-99 as written; Date.UTC would move them to the 1900s.
  date.setUTCFullYear(year, month - 1, day)
  date.setUTCHours(hour, minute, Math.min(second, 59), 0)
  const offset = sign === undefined ? 0 : (sign === '+' ? 1 : -1) * (Number(offsetHours) * 60 + Number(offsetMinutes)) * 60_000
  const local = second === 60 ? date.getTime() + 1000 : date.getTime() + (fraction ? Number(`0.${fraction}`) * 1000 : 0)
  return local - offset
}
