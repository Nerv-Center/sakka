import { expect, it, vi } from 'vitest'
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

it('makes one formatter for each language and set of parts, however many dates are shown', () => {
  const Original = Intl.DateTimeFormat
  const create = vi.spyOn(Intl, 'DateTimeFormat').mockImplementation(function (...args: ConstructorParameters<typeof Original>) { return new Original(...args) } as typeof Original)
  try {
    for (let day = 0; day < 500; day++) {
      const at = 1_700_000_000 + day * 86_400
      for (const format of [formatDate, formatDateTime, formatTime]) format(at, 'nb')
    }
    expect(create).toHaveBeenCalledTimes(3)
    expect(formatDate(1_700_000_000, 'de')).not.toBe(formatDate(1_700_000_000, 'nb'))
  } finally { create.mockRestore() }
})

it('keeps the day of dates from before standard time, when offsets had seconds', () => {
  const zone = process.env.TZ
  try {
    process.env.TZ = 'Europe/Stockholm'
    expect(formatDate('1890-05-01T00:00', 'en-GB')).toBe('1 May 1890')
    expect(formatDateTime('1890-05-01T00:00', 'en-GB')).toBe('1 May 1890, 0:00')
    expect(formatDate('0050-05-01T00:00', 'en-GB')).toBe(new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short', year: 'numeric' }).format(new Date('0050-05-01T00:00')))
  } finally {
    if (zone === undefined) delete process.env.TZ
    else process.env.TZ = zone
  }
})

it('follows a change of the time zone', () => {
  const zone = process.env.TZ
  const winter = Date.UTC(2026, 0, 15, 23, 30) / 1000, summer = Date.UTC(2026, 6, 15, 23, 30) / 1000
  const shown = () => [winter, summer].map(at => formatDateTime(at, 'en-GB'))
  try {
    process.env.TZ = 'Europe/Stockholm'
    expect(shown()).toEqual(['16 Jan 2026, 0:30', '16 Jul 2026, 1:30'])
    process.env.TZ = 'America/New_York'
    expect(shown()).toEqual(['15 Jan 2026, 18:30', '15 Jul 2026, 19:30'])
  } finally {
    if (zone === undefined) delete process.env.TZ
    else process.env.TZ = zone
  }
})

const dateParts = { day: 'numeric', month: 'short', year: 'numeric' } as const
const timeParts = { hour: 'numeric', minute: '2-digit' } as const

// Etc/GMT signs are reversed. Both clocks lie outside the range of Date if read as UTC.
for (const { iso, timeZone, clock } of [
  { iso: '+275760-09-13T00:00:00.000Z', timeZone: 'Etc/GMT-1', clock: [275760, 9, 13, 1, 0] },
  { iso: '-271821-04-20T00:00:00.000Z', timeZone: 'Etc/GMT+1', clock: [-271821, 4, 19, 23, 0] },
]) {
  for (const [name, format, parts] of [
    ['formatDate', formatDate, dateParts],
    ['formatDateTime', formatDateTime, { ...dateParts, ...timeParts }],
    ['formatTime', formatTime, timeParts],
  ] as const) {
    it.each([iso, Date.parse(iso) / 1000])(`${name} formats %j in ${timeZone}`, value => {
      const zone = process.env.TZ
      const originalZone = Intl.DateTimeFormat().resolvedOptions().timeZone
      try {
        // Warm the same formatter even when this test runs alone.
        process.env.TZ = 'UTC'
        expect(new Date(0).getTimezoneOffset()).toBe(0)
        expect(format(0, 'en-GB')).toBe(new Intl.DateTimeFormat('en-GB', { ...parts, timeZone: 'UTC' }).format(0))

        process.env.TZ = timeZone
        const instant = new Date(iso)
        expect([
          instant.getFullYear(), instant.getMonth() + 1, instant.getDate(),
          instant.getHours(), instant.getMinutes(),
        ]).toEqual(clock)
        const expected = new Intl.DateTimeFormat('en-GB', { ...parts, timeZone }).format(instant)
        expect(new Intl.DateTimeFormat('en-GB', parts).format(instant)).toBe(expected)
        expect(format(value, 'en-GB')).toBe(expected)
      } finally {
        // On Windows, deleting TZ alone leaves Node's clock in the last zone.
        process.env.TZ = zone ?? originalZone
        if (zone === undefined) delete process.env.TZ
      }
      expect(process.env.TZ).toBe(zone)
      expect(Intl.DateTimeFormat().resolvedOptions().timeZone).toBe(originalZone)
    })
  }
}
