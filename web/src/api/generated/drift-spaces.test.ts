// Drift tests for the spaces/portal/home-sections domain's GENERATED API
// contracts. Same pattern as drift.test.ts: these assert the failure modes a
// hand-written validation layer would have caught (missing field, retyped
// field, malformed nested object, additive forward-compat) - now against the
// schemas generated from the Rust structs.
//
// Note: plain Option<T> fields (and non-Option fields marked
// `#[schemars(default)]` to mirror a `skip_serializing_if`, e.g.
// FieldDef.options/collapsible) are optional in the generated contract, so
// missing-field rejection is only asserted for genuinely-required fields.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  HomeSectionsResponse, PortalConfig, SectionTypeDef,
  OkResponse, RenderTokenResponse, DeletedName, DeletedFlag, DeletedId, RemovedResponse,
} from './index'

describe('SectionTypeDef (/api/spaces/section-types, /api/home-sections)', () => {
  const valid = {
    name: 'posts',
    label: 'Posts',
    fields: [
      { name: 'section_style', label: 'Style', field_type: 'section_style', default: 'grid', options: ['grid', 'editorial'] },
    ],
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(SectionTypeDef, valid)).toBe(true)
  })
  it('accepts a minimal payload (FieldDef.options/collapsible omitted)', () => {
    const minimal = { name: 'masthead', label: 'Masthead', fields: [{ name: 'n', label: 'L', field_type: 'text' }] }
    expect(Value.Check(SectionTypeDef, minimal)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { label: _l, ...drifted } = valid
    expect(Value.Check(SectionTypeDef, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SectionTypeDef, { ...valid, fields: 'not-an-array' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(SectionTypeDef, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('HomeSectionsResponse (/api/home-sections)', () => {
  const valid = {
    sections: [{ type: 'spaces' }],
    types: [{ name: 'spaces', label: 'Spaces', fields: [] }],
    layout_fields: [{ name: 'bg_color', label: 'Background Color', field_type: 'text' }],
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(HomeSectionsResponse, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { types: _t, ...drifted } = valid
    expect(Value.Check(HomeSectionsResponse, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(HomeSectionsResponse, { ...valid, sections: 'not-an-array' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(HomeSectionsResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('PortalConfig (/api/portal/config)', () => {
  const valid = {
    sections: [{ type: 'spaces' }],
    nav_links: [{ label: 'Docs', url: '/docs' }],
    header: { logo_url: '', logo_position: 'left', logo_size: 'medium', show_title: 'true' },
    footer: { text: '' },
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(PortalConfig, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { footer: _f, ...drifted } = valid
    expect(Value.Check(PortalConfig, drifted)).toBe(false)
  })
  it('rejects a malformed nested header (the typed-chrome fidelity win — header/footer are always-computed exact shapes, not free-form)', () => {
    const { show_title: _s, ...badHeader } = valid.header
    expect(Value.Check(PortalConfig, { ...valid, header: badHeader })).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PortalConfig, { ...valid, footer: { text: 3 } })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(PortalConfig, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

// ── Shared trivial responses (crate::api::responses) — slim pairs; every
// later domain task reuses these five without re-creating them. ──────────

describe('OkResponse (shared trivial response)', () => {
  it('accepts a complete payload', () => {
    expect(Value.Check(OkResponse, { ok: true })).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(OkResponse, { ok: 'true' })).toBe(false)
  })
})

describe('RenderTokenResponse (/api/home-sections/render)', () => {
  it('accepts a complete payload', () => {
    expect(Value.Check(RenderTokenResponse, { token: 'abc123' })).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(RenderTokenResponse, { token: 42 })).toBe(false)
  })
})

describe('DeletedName (shared trivial response)', () => {
  it('accepts a complete payload', () => {
    expect(Value.Check(DeletedName, { deleted: 'my-slug' })).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(DeletedName, { deleted: 42 })).toBe(false)
  })
})

describe('DeletedFlag (shared trivial response)', () => {
  it('accepts a complete payload', () => {
    expect(Value.Check(DeletedFlag, { deleted: true })).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(DeletedFlag, { deleted: 'true' })).toBe(false)
  })
})

describe('DeletedId (shared trivial response)', () => {
  it('accepts a complete payload', () => {
    expect(Value.Check(DeletedId, { deleted: 42 })).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(DeletedId, { deleted: '42' })).toBe(false)
  })
})

describe('RemovedResponse (shared trivial response)', () => {
  it('accepts a complete payload', () => {
    expect(Value.Check(RemovedResponse, { removed: true })).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(RemovedResponse, { removed: 'true' })).toBe(false)
  })
})
