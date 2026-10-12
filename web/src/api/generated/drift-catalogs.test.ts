// Drift tests for the theme-catalogs / cards-sections authoring / components /
// layout / addons / assignments domain's GENERATED API contracts. Same
// pattern as drift.test.ts: these assert the failure modes a hand-written
// validation layer would have caught (missing field, retyped field,
// malformed nested object, additive forward-compat) - now against the
// schemas generated from the Rust structs.
//
// Note: plain Option<T> fields are optional AND nullable in the generated
// contract (schemars models serde's deserialization laxity for Option<T>
// uniformly, regardless of skip_serializing_if), so missing-field rejection
// is only asserted for genuinely-required fields. The same laxity applies to
// a bare Vec<T>/HashMap<K,V> field carrying #[serde(default)] without
// Option - schemars marks it schema-optional too (CardSpec.slots,
// AddonManifest.slots/params below), even though a real response always
// serializes it.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  CardStyleInfo, CardPayload, SectionPayload, OkKeyResponse, HtmlFragment,
  ComponentInfo, ComponentConfigState, LayoutState,
  AddonSlot, AddonType, AddonPlacement, CssResponse, SnippetDef,
} from './index'

describe('CardPayload (getCard)', () => {
  const valid = {
    css: '.space-card--terminal { color: red; }',
    spec: {
      style: 'terminal',
      corners: true,
      divider: false,
      slots: [{ region: 'title', source: 'name', effect: 'goo' }],
    },
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(CardPayload, valid)).toBe(true)
  })
  it('rejects a missing required nested field (CardSpec.style)', () => {
    const { style: _s, ...specMissingStyle } = valid.spec
    expect(Value.Check(CardPayload, { ...valid, spec: specMissingStyle })).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(CardPayload, { ...valid, css: 42 })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(CardPayload, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('SectionPayload (getSection)', () => {
  const valid = {
    css: '.section--editorial { display: grid; }',
    spec: {
      style: 'editorial',
      slots: [{ region: 'title', source: 'title', effect: null }],
    },
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(SectionPayload, valid)).toBe(true)
  })
  it('rejects a missing required nested field (SectionSpec.style)', () => {
    const { style: _s, ...specMissingStyle } = valid.spec
    expect(Value.Check(SectionPayload, { ...valid, spec: specMissingStyle })).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SectionPayload, { ...valid, css: 42 })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(SectionPayload, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('ComponentConfigState (getComponentConfig, updateComponentConfig)', () => {
  const valid = {
    values: { depth: 'flat' },
    sources: { depth: 'theme' },
    inherited: { depth: 'flat' },
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(ComponentConfigState, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { inherited: _i, ...drifted } = valid
    expect(Value.Check(ComponentConfigState, drifted)).toBe(false)
  })
  it('rejects an out-of-enum source value', () => {
    expect(Value.Check(ComponentConfigState, { ...valid, sources: { depth: 'bogus' } })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(ComponentConfigState, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('LayoutState (getLayout, updateLayout)', () => {
  const values: LayoutState['values'] = {
    max_width: 48, sticky_nav: false, grid_min_width: 16, grid_max_columns: 0, post_width: 42, post_follows_page: false,
    toc: 'floating', show_tags: true, show_date: true, show_author: true,
  }
  const sources: LayoutState['sources'] = {
    max_width: 'builtin', sticky_nav: 'builtin', grid_min_width: 'builtin', post_width: 'builtin',
    grid_max_columns: 'builtin', post_follows_page: 'builtin',
    toc: 'builtin', show_tags: 'builtin', show_date: 'builtin', show_author: 'builtin',
  }
  const valid = { values, sources, inherited: values } satisfies LayoutState
  it('accepts a complete payload', () => {
    expect(Value.Check(LayoutState, valid)).toBe(true)
  })
  it.each([
    ['grid_max_columns', '3'],
    ['post_follows_page', 'true'],
  ])('rejects a retyped %s', (field, value) => {
    expect(Value.Check(LayoutState, { ...valid, values: { ...values, [field]: value } })).toBe(false)
  })
  it.each(['values', 'inherited', 'sources'] as const)(
    'rejects missing card or body settings in %s', (part) => {
      for (const field of ['grid_max_columns', 'post_follows_page'] as const) {
        const { [field]: _removed, ...missing } = valid[part]
        expect(Value.Check(LayoutState, { ...valid, [part]: missing })).toBe(false)
      }
    },
  )
  it('rejects a missing required field', () => {
    const { show_author: _sa, ...valuesMissing } = values
    expect(Value.Check(LayoutState, { ...valid, values: valuesMissing })).toBe(false)
  })
  it('rejects an out-of-enum source value', () => {
    expect(Value.Check(LayoutState, { ...valid, sources: { ...sources, toc: 'bogus' } })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(LayoutState, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('AddonType (getAddonTypes)', () => {
  const valid = {
    id: 'scanlines',
    manifest: {
      name: 'CRT Scanlines',
      slots: ['page-background'],
      params: {
        opacity: { default: '0.2', label: 'Opacity', control: 'range', options: [], min: '0', max: '1', step: '0.1' },
      },
      meta: { author: 'Flynn', version: '1.0.0', description: 'A scanline overlay.' },
    },
    preview_css: '.sakka-fx-scanlines { opacity: 0.2; }',
    preview_class: 'sakka-fx-scanlines',
    preview_slot: 'page-background',
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(AddonType, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { preview_class: _pc, ...drifted } = valid
    expect(Value.Check(AddonType, drifted)).toBe(false)
  })
  it('rejects an out-of-enum nested control kind', () => {
    expect(Value.Check(AddonType, {
      ...valid,
      manifest: { ...valid.manifest, params: { opacity: { ...valid.manifest.params.opacity, control: 'bogus' } } },
    })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(AddonType, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('AddonPlacement (getAddonPlacements)', () => {
  const valid = {
    slot_id: 'page-background',
    addon_id: 'scanlines',
    params: { opacity: 0.5 },
    scan: { rejected: false, findings: [{ severity: 'warn', rule: 'perf-heavy', message: 'expensive selector' }] },
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(AddonPlacement, valid)).toBe(true)
  })
  it('rejects a missing required nested field (ScanDto.rejected)', () => {
    const { rejected: _r, ...scanMissingRejected } = valid.scan
    expect(Value.Check(AddonPlacement, { ...valid, scan: scanMissingRejected })).toBe(false)
  })
  it('rejects a retyped nested field', () => {
    expect(Value.Check(AddonPlacement, {
      ...valid,
      scan: { ...valid.scan, findings: [{ ...valid.scan.findings[0], severity: 42 }] },
    })).toBe(false)
  })
  it('rejects an out-of-enum severity value', () => {
    expect(Value.Check(AddonPlacement, {
      ...valid,
      scan: { ...valid.scan, findings: [{ ...valid.scan.findings[0], severity: 'critical' }] },
    })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(AddonPlacement, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

// ── Flat/container shapes — slim pairs (accept-complete + a discriminating rejection). ──

describe('CardStyleInfo (getCardStyles)', () => {
  const valid = { key: 'terminal', has_body: true }
  it('accepts a complete payload', () => {
    expect(Value.Check(CardStyleInfo, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(CardStyleInfo, { ...valid, has_body: 'yes' })).toBe(false)
  })
})

describe('ComponentInfo (listComponents)', () => {
  const valid = { name: 'cards', label: 'Cards', icon: 'i-carbon-tile', description: 'Depth, border, and image treatment.' }
  it('accepts a complete payload', () => {
    expect(Value.Check(ComponentInfo, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(ComponentInfo, { ...valid, icon: 42 })).toBe(false)
  })
})

describe('AddonSlot (getAddonSlots)', () => {
  const valid = { id: 'card', label: 'Card', container: '.sakka-card', description: 'A post or space card in listings and grids.' }
  it('accepts a complete payload', () => {
    expect(Value.Check(AddonSlot, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(AddonSlot, { ...valid, id: 42 })).toBe(false)
  })
})

describe('SnippetDef (getSnippets)', () => {
  const valid = { label: 'Table', icon: 'table', template: '#sort-table(...)\n', cursor: 23, builtin: true }
  it('accepts a complete payload', () => {
    expect(Value.Check(SnippetDef, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SnippetDef, { ...valid, builtin: 'yes' })).toBe(false)
  })
})

describe('OkKeyResponse (putCard, putSection)', () => {
  const valid = { ok: true, key: 'terminal' }
  it('accepts a complete payload', () => {
    expect(Value.Check(OkKeyResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(OkKeyResponse, { ...valid, key: 42 })).toBe(false)
  })
})

describe('HtmlFragment (heroPreview)', () => {
  const valid = { html: '<div class="hero">...</div>' }
  it('accepts a complete payload', () => {
    expect(Value.Check(HtmlFragment, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(HtmlFragment, { html: 42 })).toBe(false)
  })
})

describe('CssResponse (previewAddons)', () => {
  const valid = { css: '.sakka-card { color: red; }' }
  it('accepts a complete payload', () => {
    expect(Value.Check(CssResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(CssResponse, { css: 42 })).toBe(false)
  })
})
