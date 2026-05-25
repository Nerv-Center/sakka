import { describe, it, expect } from 'vitest'
import { bundleLandingPath, bundleById } from './bundles'

describe('bundleLandingPath', () => {
  it('editor bundle lands on the posts atom, not directly into the editor', () => {
    // Landing inside /write makes the Back button no-op because backTarget
    // resolves to the user's landing — i.e. /write itself.
    expect(bundleLandingPath('editor')).toBe('/editor/posts')
  })

  it('admin bundle navigates to first atom (no directRoute)', () => {
    expect(bundleLandingPath('admin')).toBe('/admin/dashboard')
  })

  it('unknown bundle returns /admin/dashboard fallback', () => {
    expect(bundleLandingPath('nonexistent')).toBe('/admin/dashboard')
  })
})

describe('bundleById', () => {
  it('editor bundle has no directRoute (lands on atoms list)', () => {
    const bundle = bundleById('editor')
    expect(bundle?.directRoute).toBeUndefined()
  })

  it('admin bundle has no directRoute', () => {
    const bundle = bundleById('admin')
    expect(bundle?.directRoute).toBeUndefined()
  })

  it('editor bundle still has atoms array for navigation', () => {
    const bundle = bundleById('editor')
    expect(bundle?.atoms.length).toBeGreaterThan(0)
    expect(bundle?.atoms).toContain('posts')
  })
})
