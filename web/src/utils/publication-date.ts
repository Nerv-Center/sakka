/** Compare publication instants, keeping unknown legacy dates before known ones. */
export function comparePublicationDates(left: string, right: string): number {
  const a = Date.parse(left), b = Date.parse(right)
  if (Number.isNaN(a)) return Number.isNaN(b) ? 0 : -1
  if (Number.isNaN(b)) return 1
  return a - b
}

/** Split publication metadata for local editing without rewriting an unchanged value. */
export function publicationDateParts(value: string): { date: string; time: string } {
  if (/^\d{4}-\d{2}-\d{2}$/.test(value)) return { date: value, time: '' }
  // Keep incomplete local edits available for correction and draft recovery.
  const incomplete = /^(\d{4}-\d{2}-\d{2})?T(\d{2}:\d{2}(?::\d{2})?)?$/.exec(value)
  if (incomplete) return { date: incomplete[1] ?? '', time: incomplete[2] ?? '' }
  const parsed = new Date(value)
  if (Number.isNaN(parsed.getTime())) return { date: '', time: '' }
  const pad = (n: number) => String(n).padStart(2, '0')
  return {
    date: `${String(parsed.getFullYear()).padStart(4, '0')}-${pad(parsed.getMonth() + 1)}-${pad(parsed.getDate())}`,
    time: `${pad(parsed.getHours())}:${pad(parsed.getMinutes())}:${pad(parsed.getSeconds())}`,
  }
}

export function isPublicationDateValid(value: string): boolean {
  if (value.length > 35) return false
  const match = /^(\d{4}-\d{2}-\d{2})(?:T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?(?:Z|[+-]\d{2}:\d{2}))?$/.exec(value)
  if (!match) return false
  const day = new Date(`${match[1]}T00:00:00Z`)
  return !Number.isNaN(day.getTime()) && day.toISOString().slice(0, 10) === match[1] &&
    !Number.isNaN(new Date(value).getTime())
}

/** Keep the authoring timezone in the timestamp so calendar labels stay stable. */
export function publicationDateValue(date: string, time: string): string | null {
  if (!isPublicationDateValid(date)) return null
  if (!time) return date
  if (!/^\d{2}:\d{2}(?::\d{2})?$/.test(time)) return null
  const local = new Date(`${date}T${time}`)
  if (Number.isNaN(local.getTime())) return null
  const parts = publicationDateParts(local.toISOString())
  const seconds = time.length === 5 ? `${time}:00` : time
  if (parts.date !== date || parts.time !== seconds) return null
  const offset = -local.getTimezoneOffset()
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date}T${seconds}${offset >= 0 ? '+' : '-'}${pad(Math.floor(Math.abs(offset) / 60))}:${pad(Math.abs(offset) % 60)}`
}

/** The value of a local date and time field for `time`: its minute in this browser's timezone, or '' when it cannot be read. */
export function localTimeValue(time: string | null): string {
  const date = new Date(time ?? '')
  if (Number.isNaN(date.getTime())) return ''
  const pad = (n: number, digits = 2) => String(n).padStart(digits, '0')
  return `${pad(date.getFullYear(), 4)}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}
