import { describe, it, expect } from 'vitest'
import { resolveLicense } from './resolveLicense'
import type { SiteConfig, SpaceInfo } from '@/api/types'

// Minimal mock factories — use just enough fields to satisfy TypeScript
function mockSpace(overrides: Partial<SpaceInfo> = {}): SpaceInfo {
  return {
    slug: 'test-space',
    name: 'Test Space',
    description: null,
    theme: null,
    space_type: 'default',
    layout: null,
    cover: null,
    cover_display: null,
    cover_remix_id: null,
    visibility: 'public',
    default_visibility: null,
    default_license: null,
    backend_name: null,
    git_remote: null,
    ...overrides,
  } as SpaceInfo
}

function mockSiteConfig(overrides: Partial<SiteConfig> = {}): SiteConfig {
  return {
    title: 'Test Site',
    base_url: 'http://localhost',
    description: null,
    default_theme: null,
    posts_per_page: null,
    locale: null,
    date_format: null,
    default_license: null,
    allow_custom_js: false,
    show_license_footer: false,
    show_license_badge: false,
    ...overrides,
  } as SiteConfig
}

describe('resolveLicense', () => {
  it('returns the post license when explicitly set, fromDefault=false', () => {
    const result = resolveLicense('CC-BY-4.0', mockSpace(), mockSiteConfig())
    expect(result.slug).toBe('CC-BY-4.0')
    expect(result.fromDefault).toBe(false)
    expect(result.name).toBe('CC BY 4.0')
  })

  it('falls back to space default_license when post has none, fromDefault=true', () => {
    const space = mockSpace({ default_license: 'CC-BY-SA-4.0' })
    const result = resolveLicense(null, space, mockSiteConfig())
    expect(result.slug).toBe('CC-BY-SA-4.0')
    expect(result.fromDefault).toBe(true)
    expect(result.name).toBe('CC BY-SA 4.0')
  })

  it('falls back to site default_license when post AND space have none', () => {
    const site = mockSiteConfig({ default_license: 'CC0-1.0' })
    const result = resolveLicense(null, mockSpace(), site)
    expect(result.slug).toBe('CC0-1.0')
    expect(result.fromDefault).toBe(true)
    expect(result.name).toBe('CC0 1.0 (Public Domain)')
  })

  it('space default takes precedence over site default when both set', () => {
    const space = mockSpace({ default_license: 'CC-BY-4.0' })
    const site = mockSiteConfig({ default_license: 'CC-BY-SA-4.0' })
    const result = resolveLicense(null, space, site)
    expect(result.slug).toBe('CC-BY-4.0')
    expect(result.fromDefault).toBe(true)
    expect(result.name).toBe('CC BY 4.0')
  })

  it('returns "All Rights Reserved" fallback when nothing in the chain has a value', () => {
    const result = resolveLicense(null, mockSpace(), mockSiteConfig())
    expect(result.name).toBe('All Rights Reserved')
    expect(result.fromDefault).toBe(true)
    expect(result.slug).toBe(null)
  })

  it('handles unknown license slugs by passing them through as the display name', () => {
    const result = resolveLicense('CUSTOM-LICENSE-X', mockSpace(), mockSiteConfig())
    expect(result.slug).toBe('CUSTOM-LICENSE-X')
    expect(result.name).toBe('CUSTOM-LICENSE-X')
    expect(result.fromDefault).toBe(false)
  })

  it('handles undefined space and siteConfig gracefully (null-safety)', () => {
    const result = resolveLicense(null, undefined, null)
    expect(result.name).toBe('All Rights Reserved')
    expect(result.slug).toBe(null)
    expect(result.fromDefault).toBe(true)
  })
})
