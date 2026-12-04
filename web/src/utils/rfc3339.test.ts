import { describe, expect, it } from 'vitest'
import { parseRfc3339 } from './rfc3339'

const at = (text: string) => Date.parse(text)

describe('parseRfc3339', () => {
  it('reads every form the server parser accepts', () => {
    expect(parseRfc3339('2000-01-01T00:00:00Z')).toBe(at('2000-01-01T00:00:00Z'))
    expect(parseRfc3339('2000-01-01t00:00:00.5z')).toBe(at('2000-01-01T00:00:00.500Z'))
    expect(parseRfc3339('2000-01-01 00:00:00+00:00')).toBe(at('2000-01-01T00:00:00Z'))
    expect(parseRfc3339('2000-01-01T00:00:00+09:00')).toBe(at('1999-12-31T15:00:00Z'))
    expect(parseRfc3339('2000-01-01T00:00:00−05:00')).toBe(at('2000-01-01T05:00:00Z'))
    expect(parseRfc3339('2000-01-01T00:00:00+23:59')).toBe(at('1999-12-31T00:01:00Z'))
    expect(parseRfc3339('2000-01-01T00:00:00-23:59')).toBe(at('2000-01-01T23:59:00Z'))
    expect(parseRfc3339('2000-02-29T00:00:00Z')).toBe(at('2000-02-29T00:00:00Z'))
    expect(parseRfc3339('0001-01-01T00:00:00Z')).toBe(at('0001-01-01T00:00:00Z'))
    expect(parseRfc3339('2000-01-01T00:00:00.123456789Z')).toBeCloseTo(at('2000-01-01T00:00:00.123Z') + 0.456789, 6)
  })

  it('counts second 60 as the start of the next minute, fraction or not', () => {
    expect(parseRfc3339('1999-12-31T23:59:60Z')).toBe(at('2000-01-01T00:00:00Z'))
    expect(parseRfc3339('1999-12-31T23:59:60.9Z')).toBe(at('2000-01-01T00:00:00Z'))
  })

  it('refuses every form the server parser refuses', () => {
    for (const text of [
      '', 'not a time', '9999-12-31', '9999-12-31T23:59:59', '2099-06-01 09:00',
      '2099-01-01T00:00:00 +05:00', '2099-01-01T00:00:00.Z', '2099-01-01T00:00:00junkZ',
      '2099-02-30T00:00:00Z', '2100-02-29T00:00:00Z', '2099-13-01T00:00:00Z', '2099-00-10T00:00:00Z',
      '2099-01-00T00:00:00Z', '2099-01-01T24:00:00Z', '2099-01-01T00:60:00Z', '2099-01-01T00:00:61Z',
      '2099-01-01T00:00:00+24:00', '2099-01-01T00:00:00+05:60', '2099-01-01T00:00:00Z ', '2099-01-01T00:00:00+0500',
      '٢099-01-01T00:00:00Z',
    ]) expect(parseRfc3339(text), text).toBeNull()
  })
})
