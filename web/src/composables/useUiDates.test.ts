import { describe, it, expect, vi } from 'vitest'
import { createApp, defineComponent, h, type Ref } from 'vue'
import { createI18n } from 'vue-i18n'
import { useUiDates } from './useUiDates'

process.env.TZ = 'UTC'

function mountDates(locale: string) {
  const i18n = createI18n({ legacy: false, locale: locale as 'en-US', messages: { 'en-US': {} } })
  let dates!: ReturnType<typeof useUiDates>
  const host = document.createElement('div')
  createApp(defineComponent({ setup() { dates = useUiDates(); return () => h('i') } })).use(i18n).mount(host)
  return { dates, i18n }
}

describe('useUiDates', () => {
  // Intl takes its default locale from the machine, not from navigator, so
  // the test runs two UI languages instead: text in the machine's language
  // reads the same in both and fails one of the two checks on any machine.
  it('formats with the UI language, not the browser language', () => {
    const inTwoDays = Math.floor(Date.now() / 1000) + 2 * 86400 + 60
    const en = mountDates('en').dates
    expect([en.date(1792591509), en.dateTime(1792591509), en.relative(inTwoDays)])
      .toEqual(['Oct 21, 2026', 'Oct 21, 2026, 2:05 PM', 'in 2 days'])
    const de = mountDates('de').dates
    expect([de.date(1792591509), de.dateTime(1792591509), de.relative(inTwoDays)])
      .toEqual(['21. Okt. 2026', '21. Okt. 2026, 14:05', 'übermorgen'])
  })

  it('reads the language each call so a language switch applies', () => {
    const { dates, i18n } = mountDates('en')
    ;(i18n.global.locale as unknown as Ref<string>).value = 'de'
    expect(dates.date(1792591509)).toBe('21. Okt. 2026')
  })

  it('accepts date strings', () => {
    const { dates } = mountDates('en')
    expect(dates.date('2026-10-21T14:05:09Z')).toBe('Oct 21, 2026')
  })

  it('keeps a bare calendar day on its own day in any time zone', () => {
    const { dates } = mountDates('en')
    expect(dates.date('2026-10-21')).toBe('Oct 21, 2026')
  })

  it('returns nothing for a missing or unreadable date instead of throwing', () => {
    const { dates } = mountDates('en')
    expect(dates.date('')).toBe('')
    expect(dates.date('not a date')).toBe('')
    expect(dates.dateTime(NaN)).toBe('')
    expect(dates.relative('')).toBe('')
  })

  it('words a distance from now', () => {
    const { dates } = mountDates('en')
    expect(dates.relative(Math.floor(Date.now() / 1000) + 2 * 86400 + 60)).toBe('in 2 days')
    expect(dates.relative(new Date(Date.now() + 2 * 86400000 + 60000).toISOString())).toBe('in 2 days')
  })

  it('reads a bare date as a calendar day in the relative wording, west of UTC', () => {
    process.env.TZ = 'America/Los_Angeles'
    vi.useFakeTimers()
    try {
      // 23:00 on Oct 21 in Los Angeles, which is already Oct 22 in UTC.
      vi.setSystemTime(new Date('2026-10-22T06:00:00Z'))
      const { dates } = mountDates('en')
      expect(dates.relative('2026-10-21')).toBe('23 hours ago')
    } finally {
      vi.useRealTimers()
      process.env.TZ = 'UTC'
    }
  })
})
