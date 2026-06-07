import { describe, it, expect } from 'vitest'
import { bundleLandingPath, bundleById } from './bundles'

describe('bundleLandingPath', () => {
  it('admin bundle navigates to first atom (no directRoute)', () => {
    expect(bundleLandingPath('admin')).toBe('/admin/dashboard')
  })

  it('unknown bundle returns /admin/dashboard fallback', () => {
    expect(bundleLandingPath('nonexistent')).toBe('/admin/dashboard')
  })

  it('the retired editor bundle resolves to the fallback', () => {
    // The contributor "editor" bundle was removed when BundleLayout was
    // retired; contributors now work in the scope-primary shell. A lingering
    // default_bundle='editor' on a user record must degrade gracefully to the
    // fallback rather than crash.
    expect(bundleLandingPath('editor')).toBe('/admin/dashboard')
  })
})

describe('bundleById', () => {
  it('admin bundle has no directRoute', () => {
    const bundle = bundleById('admin')
    expect(bundle?.directRoute).toBeUndefined()
  })

  it('the retired editor bundle is no longer registered', () => {
    expect(bundleById('editor')).toBeUndefined()
  })
})
