import { describe, it, expect } from 'vitest'
import { toMillis } from './logEntry'

describe('toMillis', () => {
  it('multiplies unix seconds to milliseconds', () => {
    expect(toMillis(1_700_000_000)).toBe(1_700_000_000_000)
  })

  it('parses a Z-suffixed ISO string as-is', () => {
    expect(toMillis('2026-07-21T14:29:00Z')).toBe(Date.parse('2026-07-21T14:29:00Z'))
  })

  it('parses an offset-suffixed ISO string as-is', () => {
    expect(toMillis('2026-07-21T14:29:00+02:00')).toBe(Date.parse('2026-07-21T14:29:00+02:00'))
  })

  it('reads a timezone-less datetime as UTC, not the browser-local zone', () => {
    // sqlite's `datetime('now')` default (what a single-hit connection_log
    // row keeps, since only the dedup UPDATE path stamps an ISO-Z value) has
    // no zone marker at all, e.g. "2026-07-21 14:29:00". Date.parse alone
    // would read that as local time, which is wrong in any non-UTC browser.
    expect(toMillis('2026-07-21 14:29:00')).toBe(Date.parse('2026-07-21T14:29:00Z'))
  })
})
