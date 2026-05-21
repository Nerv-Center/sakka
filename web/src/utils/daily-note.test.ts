import { describe, it, expect } from 'vitest'
import { todayDateSlug, formatDateTitle, isDailyNoteSlug } from './daily-note'

describe('isDailyNoteSlug', () => {
  it('matches valid YYYY-MM-DD slugs', () => {
    expect(isDailyNoteSlug('2026-05-21')).toBe(true)
    expect(isDailyNoteSlug('2000-01-01')).toBe(true)
    expect(isDailyNoteSlug('1999-12-31')).toBe(true)
  })

  it('rejects non-date slugs', () => {
    expect(isDailyNoteSlug('hello')).toBe(false)
    expect(isDailyNoteSlug('2026-5-1')).toBe(false)  // not zero-padded
    expect(isDailyNoteSlug('26-05-21')).toBe(false)   // 2-digit year
    expect(isDailyNoteSlug('2026-05-21-extra')).toBe(false)
    expect(isDailyNoteSlug('')).toBe(false)
    expect(isDailyNoteSlug('2026/05/21')).toBe(false)
  })
})

describe('formatDateTitle', () => {
  it('formats YYYY-MM-DD to human title', () => {
    expect(formatDateTitle('2026-05-21')).toBe('May 21, 2026')
    expect(formatDateTitle('2000-01-01')).toBe('January 1, 2000')
    expect(formatDateTitle('1999-12-31')).toBe('December 31, 1999')
    expect(formatDateTitle('2026-02-09')).toBe('February 9, 2026')
  })

  it('returns null for non-daily-note slugs', () => {
    expect(formatDateTitle('hello')).toBe(null)
    expect(formatDateTitle('2026-05')).toBe(null)
    expect(formatDateTitle('')).toBe(null)
  })

  it('returns null for invalid month numbers', () => {
    expect(formatDateTitle('2026-00-01')).toBe(null)
    expect(formatDateTitle('2026-13-01')).toBe(null)
  })

  it('all 12 months are formatted correctly', () => {
    const months = [
      'January', 'February', 'March', 'April', 'May', 'June',
      'July', 'August', 'September', 'October', 'November', 'December',
    ]
    months.forEach((name, i) => {
      const slug = `2026-${String(i + 1).padStart(2, '0')}-15`
      expect(formatDateTitle(slug)).toBe(`${name} 15, 2026`)
    })
  })
})

describe('todayDateSlug', () => {
  it('returns a string matching YYYY-MM-DD', () => {
    const slug = todayDateSlug()
    expect(isDailyNoteSlug(slug)).toBe(true)
  })

  it('matches the current local date', () => {
    const d = new Date()
    const expected = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`
    expect(todayDateSlug()).toBe(expected)
  })
})
