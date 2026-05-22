import { describe, it, expect } from 'vitest'
import { bundleLandingPath, bundleById } from './bundles'

describe('bundleLandingPath', () => {
  it('editor bundle navigates directly to /write', () => {
    expect(bundleLandingPath('editor')).toBe('/write')
  })

  it('admin bundle navigates to first atom (no directRoute)', () => {
    expect(bundleLandingPath('admin')).toBe('/admin/dashboard')
  })

  it('unknown bundle returns /admin/dashboard fallback', () => {
    expect(bundleLandingPath('nonexistent')).toBe('/admin/dashboard')
  })
})

describe('bundleById', () => {
  it('editor bundle has directRoute set to /write', () => {
    const bundle = bundleById('editor')
    expect(bundle?.directRoute).toBe('/write')
  })

  it('admin bundle has no directRoute', () => {
    const bundle = bundleById('admin')
    expect(bundle?.directRoute).toBeUndefined()
  })

  it('editor bundle still has atoms array for escape-hatch navigation', () => {
    const bundle = bundleById('editor')
    expect(bundle?.atoms.length).toBeGreaterThan(0)
    expect(bundle?.atoms).toContain('posts')
  })
})
