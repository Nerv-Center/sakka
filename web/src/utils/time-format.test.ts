import { expect, it } from 'vitest'
import { formatDate, formatDateTime, formatRelative, formatTime } from './time-format'

// Built from local parts, so the expected text does not depend on the machine's time zone.
const noon = new Date(2026, 10, 12, 14, 2)
const seconds = noon.getTime() / 1000

it('formats Unix seconds and date strings with day, short month, year, hour and minute', () => {
  expect(formatDateTime(seconds, 'en-GB')).toBe('12 Nov 2026, 14:02')
  expect(formatDateTime(noon.toISOString(), 'en-GB')).toBe('12 Nov 2026, 14:02')
})

it('writes the hour without a leading zero in 12-hour locales', () => {
  const morning = new Date(2026, 10, 17, 4, 55).getTime() / 1000
  expect(formatDateTime(morning, 'en-US')).toBe('Nov 17, 2026, 4:55 AM')
  expect(formatTime(morning, 'en-US')).toBe('4:55 AM')
})

it('formats the date and the time on their own', () => {
  expect(formatDate(seconds, 'en-GB')).toBe('12 Nov 2026')
  expect(formatTime(seconds, 'en-GB')).toBe('14:02')
})

it.each([
  [0, 'now'],
  [-30, '30 seconds ago'],
  [-120, '2 minutes ago'],
  [-3 * 3600, '3 hours ago'],
  [-86_400, 'yesterday'],
  [-3 * 86_400, '3 days ago'],
  [-14 * 86_400, '2 weeks ago'],
  [-90 * 86_400, '3 months ago'],
  [-800 * 86_400, '2 years ago'],
  [3600, 'in 1 hour'],
])('describes a time %i seconds from now as %j', (offset, text) => {
  expect(formatRelative(seconds + offset, noon.getTime(), 'en')).toBe(text)
})
