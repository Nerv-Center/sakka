import { describe, expect, it } from 'vitest'
import { createCoordinates } from './source-coordinates'

describe('raw source coordinates', () => {
  it('preserves raw bytes while mapping mixed separators to view offsets', () => {
    const map = createCoordinates('a\r\n😀\rb\n')
    expect(map.rawByteToUtf16(7)).toBe(5)
    expect(map.rawUtf16ToByte(5)).toBe(7)
    expect(map.rawByteToView(7)).toBe(4)
    expect(map.viewToRawByte(4)).toBe(7)
    expect(map.viewToRawByte(7)).toBe(10)
    expect(map.paragraphSeparator(8)).toBe('\r')
    expect(map.paragraphSeparator(0)).toBe('\r\n')
    expect(createCoordinates('abc').paragraphSeparator(0)).toBe('\n')
  })

  it('rejects interior CRLF, UTF-8, surrogate, fractional and out-of-range boundaries', () => {
    const map = createCoordinates('a\r\n😀')
    for (const value of [2, 4, 5, 6, -1, 8, 0.5, Number.NaN]) {
      expect(map.rawByteToUtf16(value)).toEqual({ code: 'invalid_boundary' })
      expect(map.rawByteToView(value)).toEqual({ code: 'invalid_boundary' })
    }
    for (const value of [2, 4, -1, 6, 0.5]) expect(map.rawUtf16ToByte(value)).toEqual({ code: 'invalid_boundary' })
    expect(map.viewToRawByte(3)).toEqual({ code: 'invalid_boundary' })
    expect(() => createCoordinates('\ud800')).toThrow()
    expect(() => createCoordinates('\udc00')).toThrow()
  })

  it('round trips deterministic randomized Unicode and EOL boundaries without normalization', () => {
    let seed = 81
    const tokens = ['a', '😀', 'e\u0301', '👩‍💻', '\n', '\r', '\r\n', '中']
    for (let run = 0; run < 40; run++) {
      let body = ''
      for (let i = 0; i < 32; i++) { seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0; body += tokens[seed % tokens.length] }
      const map = createCoordinates(body)
      for (let utf16 = 0; utf16 <= body.length; utf16++) {
        const prior = body.charCodeAt(utf16 - 1), next = body.charCodeAt(utf16)
        const invalid = (prior === 13 && next === 10) || (prior >= 0xd800 && prior <= 0xdbff && next >= 0xdc00 && next <= 0xdfff)
        const byte = map.rawUtf16ToByte(utf16)
        if (invalid) expect(byte).toEqual({ code: 'invalid_boundary' })
        else {
          expect(byte).toBe(new TextEncoder().encode(body.slice(0, utf16)).length)
          expect(map.rawByteToUtf16(byte as number)).toBe(utf16)
          const view = body.slice(0, utf16).replace(/\r\n|\r/g, '\n').length
          expect(map.rawByteToView(byte as number)).toBe(view)
          expect(map.viewToRawByte(view)).toBe(byte)
        }
      }
    }
  })
})
