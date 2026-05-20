import { describe, it, expect } from 'vitest'
import { resolveAutosaveInterval } from './autosave-interval'

describe('resolveAutosaveInterval', () => {
  // ── User override wins ────────────────────────────────────────────────

  it('returns user override when set, ignoring notes mode', () => {
    expect(resolveAutosaveInterval('1000', true)).toBe(1000)
    expect(resolveAutosaveInterval('1000', false)).toBe(1000)
  })

  it('returns user override when set to a large value', () => {
    expect(resolveAutosaveInterval('5000', false)).toBe(5000)
  })

  // ── Kind default when no override ────────────────────────────────────

  it('returns 500ms default for notes mode when no override', () => {
    expect(resolveAutosaveInterval(null, true)).toBe(500)
  })

  it('returns 2000ms default for blog/wiki mode when no override', () => {
    expect(resolveAutosaveInterval(null, false)).toBe(2000)
  })
})
