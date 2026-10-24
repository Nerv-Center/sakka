// Drift tests for the scoped-settings domain's GENERATED API contracts. Same
// pattern as drift.test.ts: these assert the failure modes a hand-written
// validation layer would have caught (missing field, retyped field,
// malformed nested object, additive forward-compat) - now against the
// schemas generated from the Rust structs.
//
// Note: plain Option<T> fields are optional AND nullable in the generated
// contract (schemars models serde's deserialization laxity for Option<T>
// uniformly, regardless of skip_serializing_if), so missing-field rejection
// is only asserted for genuinely-required fields. `ScopeSettings.values` and
// `PatchResponse.values` carry arbitrary per-key JSON (the settings manifest
// types each value, not the wire contract), so they lower to an unconstrained
// schema - retyping their contents can't be asserted as a rejection, only
// their own presence as a required key.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  SettingsResponse, ScopeSettings, PatchResponse, SettingsExport, ImportResult,
} from './index'

describe('SettingsResponse (getSettings)', () => {
  const valid = {
    config: {
      title: 'My Site',
      base_url: 'https://example.test',
      description: null,
      default_theme: null,
      homepage_theme: 'vanilla-base',
      posts_per_page: 10,
      locale: null,
      date_format: null,
      default_license: null,
      default_visibility: null,
      editor: { tinymist_lsp: true },
      allow_custom_js: false,
      show_license_footer: true,
      show_license_badge: true,
    },
    themes: ['vanilla'],
    runtime_settings: { 'site.title': 'My Site' },
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(SettingsResponse, valid)).toBe(true)
  })
  it('rejects a missing required nested field (config.title)', () => {
    const { title: _t, ...configMissingTitle } = valid.config
    expect(Value.Check(SettingsResponse, { ...valid, config: configMissingTitle })).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SettingsResponse, { ...valid, themes: 'vanilla' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(SettingsResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('ScopeSettings (getScopedUserSettings, getSpaceScopedSettings, putInstanceSecret, deleteInstanceSecret)', () => {
  const valid = {
    values: { 'site.title': 'My Site', 'site.posts_per_page': 10 },
    secrets_set: { 'security.abuseipdb_key': true },
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(ScopeSettings, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { values: _v, ...drifted } = valid
    expect(Value.Check(ScopeSettings, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(ScopeSettings, { ...valid, secrets_set: { 'security.abuseipdb_key': 'yes' } })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(ScopeSettings, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('PatchResponse (getInstanceSettings, patchInstanceSettings, patchUserSettings, patchSpaceSettings)', () => {
  const valid = {
    values: { 'site.title': 'My Site' },
    secrets_set: { 'security.abuseipdb_key': false },
    restart_required: ['base_url'],
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(PatchResponse, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { restart_required: _r, ...drifted } = valid
    expect(Value.Check(PatchResponse, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PatchResponse, { ...valid, restart_required: 'base_url' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(PatchResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })

  // The engine's PatchResponse puts #[serde(flatten)] on its ScopeSettings
  // field - schemars 1 inlines the flatten, so `values`/`secrets_set` sit
  // alongside `restart_required` at the schema's top level rather than
  // nested under a `settings` key. A payload shaped the pre-flatten way
  // (nested) is missing the top-level `values` schemars requires, and must
  // be rejected - this pins the inlining, not just the field list.
  it('accepts the flattened wire shape with no secrets_set present', () => {
    expect(Value.Check(PatchResponse, { values: {}, restart_required: [] })).toBe(true)
  })
  it('rejects a payload that nests the settings fields under a settings key instead of flattening them', () => {
    expect(Value.Check(PatchResponse, { settings: { values: {} }, restart_required: [] })).toBe(false)
  })
})

// ── Flat/container shapes — slim pairs (accept-complete + a discriminating rejection). ──

describe('SettingsExport (exportSettings)', () => {
  const valid = {
    version: 2,
    exported_at: '2026-07-19T00:00:00Z',
    settings: { 'site.title': 'My Site' },
    infra: { base_url: 'https://example.test' },
    extra: { 'layout.max_width': '800' },
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(SettingsExport, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SettingsExport, { ...valid, version: '2' })).toBe(false)
  })
})

describe('ImportResult (importSettings)', () => {
  const valid = { imported: 3, skipped_secrets: 1 }
  it('accepts a complete payload', () => {
    expect(Value.Check(ImportResult, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(ImportResult, { ...valid, imported: '3' })).toBe(false)
  })
})
