// Guards on the GENERATED settings manifest metadata (see
// settings-manifest.ts's own header). These pin the invariants the engine
// side already unit-tests (engine/src/api/settings_manifest.rs), but from
// the artifact the frontend actually consumes - so a codegen-chain bug
// (wrong scope string, dropped entry, mis-omitted field) fails here even if
// the Rust-side data was correct going in.
import { describe, it, expect } from 'vitest'
import { SETTINGS_MANIFEST } from './settings-manifest'

const SCOPES = ['instance', 'space', 'user']

describe('SETTINGS_MANIFEST (generated from the engine settings manifest)', () => {
  it('is non-empty', () => {
    expect(SETTINGS_MANIFEST.length).toBeGreaterThan(0)
  })

  it('every entry has a scope in {instance, space, user}', () => {
    for (const entry of SETTINGS_MANIFEST) {
      expect(SCOPES).toContain(entry.scope)
    }
  })

  it('keys are unique within each scope', () => {
    const seen = new Set<string>()
    for (const entry of SETTINGS_MANIFEST) {
      const id = `${entry.scope}:${entry.key}`
      expect(seen.has(id)).toBe(false)
      seen.add(id)
    }
  })

  it('flags exactly the known 4 secret-flagged keys', () => {
    const secretKeys = SETTINGS_MANIFEST.filter(e => e.flags.includes('secret')).map(e => e.key).sort()
    expect(secretKeys).toEqual([
      'crawler.canary_secret',
      'security.abuseipdb_key',
      'security.crowdsec_key',
      'security.getipintel_email',
    ].sort())
  })

  it('maps the site.title <-> title legacy_field pair', () => {
    const entry = SETTINGS_MANIFEST.find(e => e.key === 'site.title' && e.scope === 'instance')
    expect(entry).toBeDefined()
    expect(entry?.legacy_field).toBe('title')
  })

  it('omits max for the u64::MAX-bounded site.posts_per_page, and a zero min', () => {
    const entry = SETTINGS_MANIFEST.find(e => e.key === 'site.posts_per_page')
    expect(entry).toBeDefined()
    expect(entry?.type.kind).toBe('uint')
    expect(entry?.type.max).toBeUndefined()
    expect(entry?.type.min).toBeUndefined()
  })

  it('bounds invite_ttl_hours to 1 through 8760 hours', () => {
    const entry = SETTINGS_MANIFEST.find(e => e.key === 'invite_ttl_hours')
    expect(entry?.type).toEqual({ kind: 'uint', min: 1, max: 8760 })
  })

  it('keeps both bounds for the split-ratio float', () => {
    const entry = SETTINGS_MANIFEST.find(e => e.key === 'split-ratio' && e.scope === 'user')
    expect(entry).toBeDefined()
    expect(entry?.type.kind).toBe('float')
    expect(entry?.type.min).toBe(0)
    expect(entry?.type.max).toBe(100)
  })

  // web/src/api/client.ts builds a legacy-field -> key map and a Secret-flag
  // routing table straight off this array. The checks below pin the generic
  // iteration patterns it needs, since a narrower-than-intended TS type here
  // would otherwise only surface as a build failure in client.ts.
  it('supports building a legacy_field -> key map generically', () => {
    const byLegacyField = new Map(
      SETTINGS_MANIFEST.filter(e => e.legacy_field !== undefined).map(e => [e.legacy_field, e.key]),
    )
    expect(byLegacyField.get('title')).toBe('site.title')
    expect(byLegacyField.get('theme')).toBe('theme')
  })

  it('supports enumerating enum-typed entries and their allowed values', () => {
    const style = SETTINGS_MANIFEST.find(e => e.key === 'site.admin_bar_style')
    expect(style?.type.kind).toBe('enum')
    expect(style?.type.allowed).toContain('floating')
    expect(style?.type.allowed?.includes('root')).toBe(false)
  })

  it('no longer declares the removed default_role setting', () => {
    const keys: readonly string[] = SETTINGS_MANIFEST.map(e => e.key)
    expect(keys).not.toContain('default_role')
  })

  it('supports filtering the 3 space keys that inherit an instance default', () => {
    const inheriting = SETTINGS_MANIFEST.filter(e => e.scope === 'space' && e.inherits_instance !== undefined)
    expect(inheriting.map(e => e.key).sort()).toEqual(['default_license', 'default_visibility', 'theme'])
  })
})
