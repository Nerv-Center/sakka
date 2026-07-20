// Drift tests for the themes-core domain's GENERATED API contracts. Same
// pattern as drift.test.ts: these assert the failure modes a hand-written
// validation layer would have caught (missing field, retyped field,
// malformed nested object, additive forward-compat) - now against the
// schemas generated from the Rust structs.
//
// Note: plain Option<T> fields are optional AND nullable in the generated
// contract (schemars models serde's deserialization laxity for Option<T>
// uniformly, regardless of skip_serializing_if), so missing-field rejection
// is only asserted for genuinely-required fields. ThemeManifest is the one
// type in this file with `#[serde(deny_unknown_fields)]` throughout its
// tree (a theme.toml is validated strictly on import), so its additive-field
// case is inverted: it rejects an unknown key instead of accepting one.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  ThemeManifest, ThemeTokens, ThemeOverrides, ThemeInfo,
  ThemeFile, ThemeFileContent, ThemeStructure, FontFamily,
  SavedCountScope, SavedFlagScope, ScopedValueResponse, SavedPath,
} from './index'

describe('ThemeManifest (getThemeManifest)', () => {
  const valid = {
    name: 'Terminal',
    inherits: 'vanilla-base',
    tokens: 'tokens.json',
    editable: {
      'color.accent': { control: 'color', label: 'Accent' },
    },
    presets: [{ name: 'Amber', tokens: { 'color.accent': '#ffb000' } }],
    structure: {
      chrome: { control: 'toggle', label: 'Window chrome', default: 'on' },
    },
    card: {
      style: 'terminal',
      corners: false,
      divider: false,
      slots: [{ region: 'title', source: 'name' }],
    },
    meta: { author: 'Sakka' },
    background: { effect: 'starfield', stars: 600 },
    decoration: [{ kind: 'corner', position: 'tl' }],
    slots: { card: '.term-card' },
    cards: {},
    sections: {},
    heroes: {},
    hero_decorators: {},
    layout: { max_width: 60, sticky_nav: true, toc: 'none' },
    components: { cards: { depth: 'flat' } },
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(ThemeManifest, valid)).toBe(true)
  })
  it('accepts an empty payload (every top-level field is optional)', () => {
    expect(Value.Check(ThemeManifest, {})).toBe(true)
  })
  it('rejects a missing required nested field (CardSpec.style)', () => {
    const { style: _s, ...cardMissingStyle } = valid.card
    expect(Value.Check(ThemeManifest, { ...valid, card: cardMissingStyle })).toBe(false)
  })
  it('rejects a retyped nested field', () => {
    expect(Value.Check(ThemeManifest, { ...valid, card: { ...valid.card, style: 42 } })).toBe(false)
  })
  it('rejects an unknown top-level field (deny_unknown_fields)', () => {
    expect(Value.Check(ThemeManifest, { ...valid, bogus_field: true })).toBe(false)
  })
})

describe('ThemeTokens (getThemeTokens)', () => {
  const valid = {
    values: { 'color.accent': '#2563eb' },
    darkValues: { 'color.accent': '#7fdc8a' },
    overrides: { 'color.accent': '#ffb000' },
    darkOverrides: {} as Record<string, string>,
    cssVars: { 'color.accent': '--accent' },
    cssStrings: ['--ornament-glyph'],
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(ThemeTokens, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { cssStrings: _c, ...drifted } = valid
    expect(Value.Check(ThemeTokens, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(ThemeTokens, { ...valid, cssStrings: 'not-an-array' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(ThemeTokens, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('ThemeOverrides (getThemeOverrides)', () => {
  const scopeEntry = {
    scope: 'space.kernel',
    kind: 'space',
    name: 'Kernel',
    overrides: { 'color.accent': '#00ff88' },
    overridesDark: {} as Record<string, string>,
  }
  const valid = {
    base: { 'color.accent': '#2563eb' },
    baseDark: {} as Record<string, string>,
    scopes: [scopeEntry],
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(ThemeOverrides, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { baseDark: _b, ...drifted } = valid
    expect(Value.Check(ThemeOverrides, drifted)).toBe(false)
  })
  it('rejects a malformed nested scope entry (out-of-enum kind)', () => {
    expect(Value.Check(ThemeOverrides, { ...valid, scopes: [{ ...scopeEntry, kind: 'bogus' }] })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(ThemeOverrides, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('ThemeInfo (listThemes, createTheme, importTheme)', () => {
  const valid = { slug: 'terminal', templates: ['base.html', 'home.html'] }
  it('accepts a complete payload', () => {
    expect(Value.Check(ThemeInfo, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { templates: _t, ...drifted } = valid
    expect(Value.Check(ThemeInfo, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(ThemeInfo, { ...valid, templates: 'not-an-array' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(ThemeInfo, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

// ── Flat/container shapes — slim pairs (accept-complete + a discriminating rejection). ──

describe('ThemeFile (listThemeFiles)', () => {
  const valid = { path: 'partials/header.html', kind: 'template' }
  it('accepts a complete payload', () => {
    expect(Value.Check(ThemeFile, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(ThemeFile, { ...valid, kind: 42 })).toBe(false)
  })
})

describe('ThemeFileContent (getThemeFile)', () => {
  const valid = { path: 'static/style.css', content: 'body { color: red; }' }
  it('accepts a complete payload', () => {
    expect(Value.Check(ThemeFileContent, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(ThemeFileContent, { ...valid, content: 42 })).toBe(false)
  })
})

describe('ThemeStructure (getThemeStructure)', () => {
  const valid = { values: { chrome: 'on', density: 'cozy' }, overrides: { chrome: 'off' } }
  it('accepts a complete payload', () => {
    expect(Value.Check(ThemeStructure, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(ThemeStructure, { ...valid, overrides: 'not-an-object' })).toBe(false)
  })
})

describe('FontFamily (listThemeFonts, uploadThemeFont)', () => {
  const valid = {
    family: 'Inter',
    files: [{ filename: 'inter-variable.woff2', format: 'woff2', weight: '100 900', style: 'normal', size: 20480 }],
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(FontFamily, valid)).toBe(true)
  })
  it('rejects a malformed nested file row', () => {
    expect(Value.Check(FontFamily, { ...valid, files: [{ ...valid.files[0], size: '20480' }] })).toBe(false)
  })
})

describe('SavedCountScope (putThemeTokens, putThemeStructure)', () => {
  const valid = { saved: 3, scope: 'default' }
  it('accepts a complete payload', () => {
    expect(Value.Check(SavedCountScope, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SavedCountScope, { ...valid, saved: '3' })).toBe(false)
  })
})

describe('SavedFlagScope (putThemeBackground, putThemeDecoration)', () => {
  const valid = { saved: true, scope: 'space.kernel' }
  it('accepts a complete payload', () => {
    expect(Value.Check(SavedFlagScope, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SavedFlagScope, { ...valid, saved: 'yes' })).toBe(false)
  })
})

describe('ScopedValueResponse (getThemeBackground, getThemeDecoration)', () => {
  const valid = { value: { effect: 'starfield' } as unknown, override: null as unknown }
  it('accepts a complete payload (value/override are free-form JSON)', () => {
    expect(Value.Check(ScopedValueResponse, valid)).toBe(true)
    expect(Value.Check(ScopedValueResponse, { value: null, override: { effect: 'lava' } })).toBe(true)
  })
  it('rejects a missing required key (value/override must both be present, even as null)', () => {
    const { override: _o, ...drifted } = valid
    expect(Value.Check(ScopedValueResponse, drifted)).toBe(false)
  })
})

describe('SavedPath (updateThemeFile)', () => {
  const valid = { saved: 'static/style.css' }
  it('accepts a complete payload', () => {
    expect(Value.Check(SavedPath, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SavedPath, { saved: 42 })).toBe(false)
  })
})
