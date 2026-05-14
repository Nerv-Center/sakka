import { describe, it, expect } from 'vitest'
import { resolveBundleFromMeta } from './useBundle'

describe('resolveBundleFromMeta', () => {
  it('returns the bundle when present in meta', () => {
    expect(resolveBundleFromMeta({ bundle: 'admin' })).toBe('admin')
    expect(resolveBundleFromMeta({ bundle: 'editor' })).toBe('editor')
  })

  it('returns admin when meta has no bundle', () => {
    expect(resolveBundleFromMeta({})).toBe('admin')
  })

  it('returns admin for unrecognized bundle ids', () => {
    expect(resolveBundleFromMeta({ bundle: 'rogue' })).toBe('admin')
  })

  it('handles undefined meta', () => {
    expect(resolveBundleFromMeta(undefined)).toBe('admin')
  })
})
