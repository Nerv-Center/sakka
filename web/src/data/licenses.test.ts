import { describe, it, expect } from 'vitest'
import fc from 'fast-check'
import { LICENSE_OPTIONS, licenseName } from './licenses'

describe('licenseName', () => {
  it('returns name for known slugs', () => {
    expect(licenseName('CC-BY-4.0')).toBe('CC BY 4.0')
    expect(licenseName('CC0-1.0')).toBe('CC0 1.0 (Public Domain)')
    expect(licenseName('GFDL-1.3')).toBe('GFDL 1.3')
  })

  it('returns null for empty/null/undefined', () => {
    expect(licenseName('')).toBeNull()
    expect(licenseName(null)).toBeNull()
    expect(licenseName(undefined)).toBeNull()
  })

  it('returns slug itself for unknown values', () => {
    expect(licenseName('MIT')).toBe('MIT')
    expect(licenseName('Apache-2.0')).toBe('Apache-2.0')
  })

  // ── Property tests ────────────────────────────────────────────────

  it('prop: never throws on arbitrary input', () => {
    fc.assert(fc.property(fc.string(), (s) => {
      expect(() => licenseName(s)).not.toThrow()
    }))
  })

  it('prop: known slugs always return non-null', () => {
    const knownSlugs = LICENSE_OPTIONS.filter(o => o.slug).map(o => o.slug)
    fc.assert(fc.property(
      fc.constantFrom(...knownSlugs),
      (slug) => {
        const result = licenseName(slug)
        expect(result).not.toBeNull()
        expect(result).not.toBe('')
      },
    ))
  })

  it('prop: unknown slugs return the input unchanged', () => {
    const knownSlugs = new Set(LICENSE_OPTIONS.map(o => o.slug))
    fc.assert(fc.property(
      fc.stringMatching(/^[A-Z][A-Za-z0-9.-]{2,20}$/),
      (slug) => {
        if (!knownSlugs.has(slug)) {
          expect(licenseName(slug)).toBe(slug)
        }
      },
    ))
  })
})
