import { describe, it, expect } from 'vitest'
import {
  UserInfoSchema, PostLightSchema, SpaceInfoSchema, PostFullSchema,
  UserProfileResponseSchema, UserEntrySchema, UsersListResponseSchema,
} from './schemas'

describe('UserInfoSchema (/api/auth/me)', () => {
  const valid = {
    id: 1, username: 'alice', role: 'admin',
    display_name: null, default_bundle: null, public_contributions: false,
  }

  it('accepts a complete UserInfo payload', () => {
    expect(UserInfoSchema.safeParse(valid).success).toBe(true)
  })

  it('rejects a payload missing required fields (the blank-identity drift)', () => {
    const { username: _u, role: _r, ...drifted } = valid
    expect(UserInfoSchema.safeParse(drifted).success).toBe(false)
  })

  it('rejects a retyped field', () => {
    expect(UserInfoSchema.safeParse({ ...valid, public_contributions: 'yes' }).success).toBe(false)
  })

  it('accepts an additive backend field (forward-compatible)', () => {
    expect(UserInfoSchema.safeParse({ ...valid, new_backend_field: 42 }).success).toBe(true)
  })
})

describe('PostLightSchema (PostLight.tags class)', () => {
  const valid = {
    slug: 's', title: 'T', category_slug: 'c', updated_at: 1,
    tags: ['rust'], parent_category: null, parent_slug: null,
  }

  it('accepts a complete PostLight payload', () => {
    expect(PostLightSchema.safeParse(valid).success).toBe(true)
  })

  it('rejects when tags drifts from string[]', () => {
    expect(PostLightSchema.safeParse({ ...valid, tags: 'rust' }).success).toBe(false)
    expect(PostLightSchema.safeParse({ ...valid, tags: undefined }).success).toBe(false)
  })
})

describe('SpaceInfoSchema (/spaces, /spaces/:slug)', () => {
  const valid = {
    slug: 's', name: 'Space', description: null, theme: null,
    space_type: 'blog', layout: null, cover: null, cover_display: null,
    cover_remix_id: null, visibility: 'public',
    default_visibility: null, default_license: null,
    backend_name: null, git_remote: null,
  }

  it('accepts a complete SpaceInfo payload', () => {
    expect(SpaceInfoSchema.safeParse(valid).success).toBe(true)
  })

  it('rejects a payload missing a required field', () => {
    const { visibility: _v, ...drifted } = valid
    expect(SpaceInfoSchema.safeParse(drifted).success).toBe(false)
  })

  it('rejects a retyped field (cover_remix_id must be number|null)', () => {
    expect(SpaceInfoSchema.safeParse({ ...valid, cover_remix_id: '3' }).success).toBe(false)
  })

  it('accepts an additive backend field (forward-compatible)', () => {
    expect(SpaceInfoSchema.safeParse({ ...valid, new_field: 1 }).success).toBe(true)
  })
})

describe('PostFullSchema (post editor load)', () => {
  const valid = {
    slug: 'p', title: 'T', date: '2026-01-01', tags: ['a'],
    summary: null, draft: false, publish_at: null,
    visibility: 'public', sticky: false, body: '# hi',
  }

  it('accepts a minimal PostFull (only required fields)', () => {
    expect(PostFullSchema.safeParse(valid).success).toBe(true)
  })

  it('accepts the optional fields when present, incl. nested last_editor', () => {
    const full = {
      ...valid, parent_category: 'c', parent_slug: 's',
      license: 'CC', cover: '/x.png', modified: 5,
      last_editor: { identity: 'u', user_id: 1, display_name: 'U', edit_count: 2, last_seen: 9, is_local: true },
    }
    expect(PostFullSchema.safeParse(full).success).toBe(true)
  })

  it('rejects when body is missing (a PostInfo is not a PostFull)', () => {
    const { body: _b, ...noBody } = valid
    expect(PostFullSchema.safeParse(noBody).success).toBe(false)
  })

  it('rejects when tags drifts from string[]', () => {
    expect(PostFullSchema.safeParse({ ...valid, tags: 'a' }).success).toBe(false)
  })

  it('rejects a malformed nested last_editor', () => {
    expect(PostFullSchema.safeParse({ ...valid, last_editor: { identity: 'u' } }).success).toBe(false)
  })
})

describe('UserProfileResponseSchema (/users/:identity)', () => {
  const valid = {
    identity: 'alice@host', user_id: 1, display_name: 'Alice',
    is_local: true, member_since: 100, posts_contributed: [],
  }

  it('accepts a complete profile payload', () => {
    expect(UserProfileResponseSchema.safeParse(valid).success).toBe(true)
  })

  it('accepts a non-local profile (null user_id + member_since)', () => {
    expect(UserProfileResponseSchema.safeParse({ ...valid, user_id: null, member_since: null }).success).toBe(true)
  })

  it('rejects the blank-profile drift (missing display_name)', () => {
    const { display_name: _d, ...drifted } = valid
    expect(UserProfileResponseSchema.safeParse(drifted).success).toBe(false)
  })

  it('rejects a malformed contributions row', () => {
    expect(UserProfileResponseSchema.safeParse({ ...valid, posts_contributed: [{ space: 's' }] }).success).toBe(false)
  })
})

describe('UserEntrySchema + UsersListResponseSchema (/admin/users)', () => {
  const user = {
    id: 1, username: 'bob', role: 'user', display_name: null,
    email: null, created_at: 1, updated_at: 2, providers: [],
  }

  it('accepts a complete user row', () => {
    expect(UserEntrySchema.safeParse(user).success).toBe(true)
  })

  it('rejects when providers drifts from string[]', () => {
    expect(UserEntrySchema.safeParse({ ...user, providers: null }).success).toBe(false)
  })

  it('validates the { users, total } envelope, rejecting a bad row', () => {
    expect(UsersListResponseSchema.safeParse({ users: [user], total: 1 }).success).toBe(true)
    expect(UsersListResponseSchema.safeParse({ users: [{ id: 1 }], total: 1 }).success).toBe(false)
  })
})
