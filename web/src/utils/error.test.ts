import { describe, it, expect } from 'vitest'
import fc from 'fast-check'
import { toErrorMessage } from './error'

describe('toErrorMessage', () => {
  it('extracts message from Error', () => {
    expect(toErrorMessage(new Error('boom'))).toBe('boom')
  })

  it('returns string values directly', () => {
    expect(toErrorMessage('oops')).toBe('oops')
  })

  it('returns fallback for null/undefined', () => {
    expect(toErrorMessage(null)).toBe('Something went wrong')
    expect(toErrorMessage(undefined)).toBe('Something went wrong')
  })

  it('returns fallback for numbers/objects', () => {
    expect(toErrorMessage(42)).toBe('Something went wrong')
    expect(toErrorMessage({ code: 500 })).toBe('Something went wrong')
  })

  it('uses custom fallback', () => {
    expect(toErrorMessage(null, 'custom')).toBe('custom')
  })

  // ── Property tests ──────────────────────────────────────────────

  it('prop: never throws on arbitrary input', () => {
    fc.assert(fc.property(fc.anything(), (val) => {
      expect(() => toErrorMessage(val)).not.toThrow()
    }))
  })

  it('prop: always returns a non-empty string', () => {
    fc.assert(fc.property(fc.anything(), (val) => {
      const result = toErrorMessage(val)
      expect(typeof result).toBe('string')
      expect(result.length).toBeGreaterThan(0)
    }))
  })

  it('prop: Error input returns the message', () => {
    fc.assert(fc.property(
      fc.string({ minLength: 1 }),
      (msg) => {
        expect(toErrorMessage(new Error(msg))).toBe(msg)
      },
    ))
  })

  it('prop: string input is returned unchanged', () => {
    fc.assert(fc.property(fc.string({ minLength: 1 }), (s) => {
      expect(toErrorMessage(s)).toBe(s)
    }))
  })
})
