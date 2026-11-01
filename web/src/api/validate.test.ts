import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import type { MockInstance } from 'vitest'
import { Type } from '@sinclair/typebox'
import {
  validateResponse, contractMode, resetContractLogDedupe,
  noContent, unvalidated, isUnvalidated,
} from './validate'

const Schema = Type.Object({ name: Type.String() })

describe('validateResponse', () => {
  let errorSpy: MockInstance
  beforeEach(() => {
    errorSpy = vi.spyOn(console, 'error').mockImplementation(() => {})
    resetContractLogDedupe()
  })
  afterEach(() => {
    errorSpy.mockRestore()
    contractMode.throwOnMismatch = true
  })

  it('returns the cleaned payload on a conforming response', () => {
    const out = validateResponse(Schema, { name: 'a', extra: 1 }, '/x')
    expect(out).toEqual({ name: 'a' })
    expect(errorSpy).not.toHaveBeenCalled()
  })

  it('dev mode: throws on mismatch and logs the tagged line', () => {
    contractMode.throwOnMismatch = true
    expect(() => validateResponse(Schema, { name: 5 }, '/x'))
      .toThrow('The server sent a response this page could not read')
    expect(errorSpy).toHaveBeenCalledTimes(1)
    expect(String(errorSpy.mock.calls[0]![0])).toContain('[api]')
    expect(String(errorSpy.mock.calls[0]![0])).toContain('failed validation')
  })

  it('dev mode: repeated mismatches each log (no dedupe)', () => {
    contractMode.throwOnMismatch = true
    expect(() => validateResponse(Schema, { name: 5 }, '/x')).toThrow()
    expect(() => validateResponse(Schema, { name: 5 }, '/x')).toThrow()
    expect(errorSpy).toHaveBeenCalledTimes(2)
  })

  it('prod mode: returns the cleaned payload and logs once per endpoint', () => {
    contractMode.throwOnMismatch = false
    const out = validateResponse(Schema, { name: 5, extra: true }, '/x?page=1')
    expect(out).toEqual({ name: 5 })
    const again = validateResponse(Schema, { name: 5 }, '/x?page=2')
    expect(again).toEqual({ name: 5 })
    expect(errorSpy).toHaveBeenCalledTimes(1)
  })

  it('prod mode: distinct endpoints each get their log', () => {
    contractMode.throwOnMismatch = false
    validateResponse(Schema, { name: 5 }, '/a')
    validateResponse(Schema, { name: 5 }, '/b')
    expect(errorSpy).toHaveBeenCalledTimes(2)
  })

  it('caps the logged error list at 5', () => {
    contractMode.throwOnMismatch = false
    const bad = Array.from({ length: 50 }, () => ({ name: 7 }))
    validateResponse(Type.Array(Schema), bad, '/many')
    const logged = errorSpy.mock.calls[0]![1] as unknown[]
    expect(logged.length).toBeLessThanOrEqual(5)
  })
})

describe('sentinels', () => {
  it('unvalidated carries its reason and is detected', () => {
    const u = unvalidated('free-form by design')
    expect(isUnvalidated(u)).toBe(true)
    expect(u.unvalidatedReason).toBe('free-form by design')
    expect(isUnvalidated({})).toBe(false)
    expect(isUnvalidated(noContent)).toBe(false)
    expect(isUnvalidated(null)).toBe(false)
  })
})
