// Drift tests for the GENERATED API contracts. These assert the same
// failure modes the hand-written zod layer guarded (missing field, retyped
// field, malformed nested object, additive forward-compat) - now against
// the schemas generated from the Rust structs.
//
// Note: plain Option<T> fields are optional in the generated contract
// (schemars models serde's deserialization laxity), so missing-field
// rejection is only asserted for non-Option fields.
//
// These fixtures also serve as the value-level drift gate: a regenerated
// contract with a changed field type fails Check here even though the scoped
// tsc gate updates in lockstep (single source of truth) and stays green.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  UserInfo, PostLight, SpaceInfo, PostFull, UserEntry, UserListResponse,
  UserProfileResponse, InvitationListResponse,
} from './index'

describe('UserInfo (/api/auth/me)', () => {
  const valid = {
    id: 1, username: 'alice', role: 'admin',
    display_name: null, public_contributions: false,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(UserInfo, valid)).toBe(true)
  })
  it('rejects the blank-identity drift (missing username/role)', () => {
    const { username: _u, role: _r, ...drifted } = valid
    expect(Value.Check(UserInfo, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(UserInfo, { ...valid, public_contributions: 'yes' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(UserInfo, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('PostLight (the tags drift class)', () => {
  const valid = {
    slug: 's', title: 'T', category_slug: 'c', updated_at: 1,
    tags: ['rust'], parent_category: null, parent_slug: null,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(PostLight, valid)).toBe(true)
  })
  it('rejects when tags drifts from string[]', () => {
    expect(Value.Check(PostLight, { ...valid, tags: 'rust' })).toBe(false)
    const { tags: _t, ...noTags } = valid
    expect(Value.Check(PostLight, noTags)).toBe(false)
  })
})

describe('SpaceInfo', () => {
  const valid = { slug: 's', name: 'N', space_type: 'blog', visibility: 'public', category_count: 0 }
  it('accepts a minimal payload (Option fields omitted)', () => {
    expect(Value.Check(SpaceInfo, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { visibility: _v, ...drifted } = valid
    expect(Value.Check(SpaceInfo, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(SpaceInfo, { ...valid, cover_remix_id: '3' })).toBe(false)
  })
  it('accepts only public, unlisted and private as the visibility', () => {
    for (const visibility of ['public', 'unlisted', 'private']) {
      expect(Value.Check(SpaceInfo, { ...valid, visibility })).toBe(true)
    }
    for (const visibility of ['', 'Private', 'members']) {
      expect(Value.Check(SpaceInfo, { ...valid, visibility })).toBe(false)
    }
  })
})

describe('PostFull (flattened PostInfo + nested Contributor)', () => {
  const base = {
    slug: 's', title: 'T', date: 'd', tags: [], draft: false,
    content_type: 'post', visibility: 'public', sticky: false, body: 'b',
  }
  it('accepts a minimal payload', () => {
    expect(Value.Check(PostFull, base)).toBe(true)
  })
  it('catches the content_type drift the hand-written layer missed', () => {
    const { content_type: _c, ...drifted } = base
    expect(Value.Check(PostFull, drifted)).toBe(false)
  })
  it('rejects a malformed nested last_editor (the TypeBox fidelity win)', () => {
    expect(Value.Check(PostFull, { ...base, last_editor: { totally: 'wrong' } })).toBe(false)
    const editor = { identity: 'u', user_id: 1, display_name: 'U', edit_count: 2, last_seen: 9, is_local: true }
    expect(Value.Check(PostFull, { ...base, last_editor: editor })).toBe(true)
  })
  it('rejects when body is missing (a PostInfo is not a PostFull)', () => {
    const { body: _b, ...noBody } = base
    expect(Value.Check(PostFull, noBody)).toBe(false)
  })
  it('rejects when tags drifts from string[]', () => {
    expect(Value.Check(PostFull, { ...base, tags: 'a' })).toBe(false)
  })
})

describe('UserEntry + UserListResponse (/admin/users)', () => {
  const user = {
    id: 1, username: 'bob', role: 'user', display_name: null,
    disabled: false, can_change_access: true,
    email: null, created_at: 1, updated_at: 2, providers: [],
    upload_used_bytes: 0, upload_allowance: { kind: 'default', bytes: null },
  }
  it('accepts a complete row and the envelope', () => {
    expect(Value.Check(UserEntry, user)).toBe(true)
    expect(Value.Check(UserListResponse, { users: [user], total: 1 })).toBe(true)
  })
  it('rejects when providers drifts from string[]', () => {
    expect(Value.Check(UserEntry, { ...user, providers: null })).toBe(false)
  })
  it('requires both account access fields', () => {
    const { disabled: _disabled, ...withoutDisabled } = user
    const { can_change_access: _canChangeAccess, ...withoutCapability } = user
    expect(Value.Check(UserEntry, withoutDisabled)).toBe(false)
    expect(Value.Check(UserEntry, withoutCapability)).toBe(false)
  })
  it('rejects a malformed row inside the envelope', () => {
    expect(Value.Check(UserListResponse, { users: [{ id: 1 }], total: 1 })).toBe(false)
  })
  it('rejects an unknown upload allowance kind', () => {
    expect(Value.Check(UserEntry, { ...user, upload_allowance: { kind: 'unlimited', bytes: null } })).toBe(false)
  })
})

describe('UserProfileResponse (/users/:identity)', () => {
  const valid = {
    identity: 'alice@host', user_id: 1, display_name: 'Alice',
    is_local: true, member_since: 100, posts_contributed: [],
  }
  it('accepts local and non-local profiles', () => {
    expect(Value.Check(UserProfileResponse, valid)).toBe(true)
    expect(Value.Check(UserProfileResponse, { ...valid, user_id: null, member_since: null })).toBe(true)
  })
  it('rejects a malformed contributions row', () => {
    expect(Value.Check(UserProfileResponse, { ...valid, posts_contributed: [{ space: 's' }] })).toBe(false)
  })
  it('rejects the blank-profile drift (missing display_name)', () => {
    const { display_name: _d, ...drifted } = valid
    expect(Value.Check(UserProfileResponse, drifted)).toBe(false)
  })
})

describe('InvitationListResponse (instance + space-scoped lists)', () => {
  const entry = {
    token_hash: 'h', email: null, role: 'author', invited_by: null,
    created_at: 1, expires_at: 2, used_at: null, identity_type: null,
    identity_value: null, scope_type: 'space', scope_value: 'tech',
    max_uses: 1, use_count: 0, theme: null, message: null,
    redeemers: [{ user_id: 1, username: 'u', redeemed_at: 3 }],
  }
  const counts = { active: 1, used: 0, expired: 0 }
  it('accepts the envelope with redeemers present or omitted', () => {
    expect(Value.Check(InvitationListResponse, { invitations: [entry], counts })).toBe(true)
    const { redeemers: _r, ...noRedeemers } = entry
    expect(Value.Check(InvitationListResponse, { invitations: [noRedeemers], counts })).toBe(true)
  })
  it('rejects a malformed redeemer and a missing counts envelope', () => {
    const bad = { ...entry, redeemers: [{ nope: true }] }
    expect(Value.Check(InvitationListResponse, { invitations: [bad], counts })).toBe(false)
    expect(Value.Check(InvitationListResponse, { invitations: [entry] })).toBe(false)
  })
})
