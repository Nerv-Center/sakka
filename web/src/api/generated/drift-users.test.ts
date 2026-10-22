// Drift tests for the users/permissions/members/shares/invitations-remainder
// domain's GENERATED API contracts. Same pattern as drift.test.ts: these
// assert the failure modes a hand-written validation layer would have
// caught (missing field, retyped field, malformed nested object, additive
// forward-compat) - now against the schemas generated from the Rust structs.
//
// Note: plain Option<T> fields are optional in the generated contract, so
// missing-field rejection is only asserted for genuinely-required fields.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  MySpacePermission, PermissionEntry, SpaceMemberEntry, SharedUser,
  CreateInvitationResponse, InvitationEntry, ThemeResponse, PublicInvitationResponse,
  UpdateProfileResponse,
} from './index'

describe('MySpacePermission (/api/spaces/:space/permissions/me)', () => {
  const valid = { space_visibility: 'private', role: 'author', can_read: true, can_write: true, can_customize: false }
  it('accepts a complete payload', () => {
    expect(Value.Check(MySpacePermission, valid)).toBe(true)
  })
  it('accepts no explicit per-space role, as null or simply omitted', () => {
    expect(Value.Check(MySpacePermission, { ...valid, role: null })).toBe(true)
    const { role: _r, ...withoutRole } = valid
    expect(Value.Check(MySpacePermission, withoutRole)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { can_read: _c, ...drifted } = valid
    expect(Value.Check(MySpacePermission, drifted)).toBe(false)
  })
  it('requires a typed customization capability', () => {
    const { can_customize: _c, ...missing } = valid
    expect(Value.Check(MySpacePermission, missing)).toBe(false)
    expect(Value.Check(MySpacePermission, { ...valid, can_customize: 'true' })).toBe(false)
  })
  it('rejects a role outside the closed 4-tier vocabulary (e.g. a pre-migration legacy value)', () => {
    expect(Value.Check(MySpacePermission, { ...valid, role: 'admin' })).toBe(false)
  })
  it('rejects a space visibility other than public, unlisted or private', () => {
    for (const space_visibility of ['', 'Private', 'members']) {
      expect(Value.Check(MySpacePermission, { ...valid, space_visibility })).toBe(false)
    }
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(MySpacePermission, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('PermissionEntry (/api/admin/spaces/:space/permissions, /api/admin/users/:id/permissions)', () => {
  const valid = { user_id: 1, space_slug: 'tech', role: 'editor' }
  it('accepts a complete payload', () => {
    expect(Value.Check(PermissionEntry, valid)).toBe(true)
  })
  it('accepts a pre-4-tier legacy role value (raw DB passthrough, not a closed set)', () => {
    expect(Value.Check(PermissionEntry, { ...valid, role: 'admin' })).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { space_slug: _s, ...drifted } = valid
    expect(Value.Check(PermissionEntry, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PermissionEntry, { ...valid, user_id: '1' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(PermissionEntry, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('CreateInvitationResponse (/api/admin/invitations, /api/spaces/:space/invitations)', () => {
  const valid = { token: 'raw-token-abc', token_hash: 'hash-abc', expires_at: 1700000000 }
  it('accepts a complete payload', () => {
    expect(Value.Check(CreateInvitationResponse, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { token: _t, ...drifted } = valid
    expect(Value.Check(CreateInvitationResponse, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(CreateInvitationResponse, { ...valid, expires_at: '1700000000' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(CreateInvitationResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('PublicInvitationResponse (/api/invite/:token)', () => {
  const valid = {
    role: 'author', scope_type: 'space', scope_value: 'tech',
    theme: 'lava', message: 'welcome', expires_at: 1700000000,
    site_title: 'My Site', site_description: 'A site',
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(PublicInvitationResponse, valid)).toBe(true)
  })
  it('accepts scope_value/theme/message omitted entirely, not just null', () => {
    const { scope_value: _sv, theme: _t, message: _m, ...minimal } = valid
    expect(Value.Check(PublicInvitationResponse, minimal)).toBe(true)
    expect(Value.Check(PublicInvitationResponse, { ...minimal, scope_value: null, theme: null, message: null })).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { site_title: _st, ...drifted } = valid
    expect(Value.Check(PublicInvitationResponse, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PublicInvitationResponse, { ...valid, expires_at: 'soon' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(PublicInvitationResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

// ── Flat trivial responses — slim pairs ─────────────────────────────────

describe('SharedUser (/spaces/:space/:category/posts/:slug/shares)', () => {
  const valid = { user_id: 1, username: 'alice' }
  it('accepts a complete payload', () => {
    expect(Value.Check(SharedUser, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SharedUser, { ...valid, user_id: '1' })).toBe(false)
  })
})

describe('SpaceMemberEntry (/spaces/:space/members)', () => {
  const valid = { user_id: 1, username: 'alice', role: 'editor' }
  it('accepts a complete payload', () => {
    expect(Value.Check(SpaceMemberEntry, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SpaceMemberEntry, { ...valid, role: 3 })).toBe(false)
  })
})

describe('ThemeResponse (/api/admin/invitation-themes)', () => {
  const valid = { id: 'lava', name: 'Lava Lamp', i18n: { de: 'Lavalampe' } }
  it('accepts a complete payload', () => {
    expect(Value.Check(ThemeResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(ThemeResponse, { ...valid, i18n: 'not-a-record' })).toBe(false)
  })
})

describe('InvitationEntry (/api/admin/invitations/update)', () => {
  const valid = {
    token_hash: 'hash-abc', email: null, role: 'user', invited_by: null,
    created_at: 1700000000, expires_at: 1700100000, used_at: null,
    identity_type: null, identity_value: null, scope_type: 'site', scope_value: null,
    max_uses: 1, use_count: 0, theme: null, message: null,
  }
  it('accepts a complete payload without redeemers (the update-response write path serializes the raw DB row, not InvitationEntry::from)', () => {
    expect(Value.Check(InvitationEntry, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(InvitationEntry, { ...valid, max_uses: '1' })).toBe(false)
  })
})

describe('UpdateProfileResponse (PATCH /api/profile)', () => {
  const valid = { public_contributions: true, display_name: 'Alice W.' }
  it('accepts a complete payload', () => {
    expect(Value.Check(UpdateProfileResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(UpdateProfileResponse, { ...valid, public_contributions: 'true' })).toBe(false)
  })
})
