import { describe, expect, it } from 'vitest'
import { comparePublicationDates, isPublicationDateValid, publicationDateParts, publicationDateValue } from './publication-date'

describe('publication date editing', () => {
  it('sorts offsets chronologically and places invalid legacy dates last', () => {
    const dates = ['2026-01-02T02:00:00+09:00', '2026-01-01T23:00:53-01:00', 'bad', '2026-01-01']
    expect(dates.sort((a, b) => comparePublicationDates(b, a))).toEqual([
      '2026-01-01T23:00:53-01:00', '2026-01-02T02:00:00+09:00', '2026-01-01', 'bad',
    ])
  })
  it('keeps date-only values independent of local timezone', () => {
    expect(publicationDateParts('2026-10-09')).toEqual({ date: '2026-10-09', time: '' })
    expect(publicationDateValue('2026-10-09', '')).toBe('2026-10-09')
  })
  it('roundtrips local seconds with an explicit offset', () => {
    const value = publicationDateValue('2026-10-09', '12:34:53')!
    expect(isPublicationDateValid(value)).toBe(true)
    expect(publicationDateParts(value)).toEqual({ date: '2026-10-09', time: '12:34:53' })
  })
  it.each(['', '2026-02-30', '2026-10-09T12:00', '2026-10-09T25:00:00Z', 'T12:00:53'])('rejects invalid or incomplete metadata %s', value => {
    expect(isPublicationDateValid(value)).toBe(false)
  })
  it('does not silently normalize an impossible calendar date', () => {
    expect(publicationDateValue('2026-02-30', '')).toBeNull()
    expect(publicationDateValue('2026-02-30', '12:00')).toBeNull()
  })
})
