import { describe, it, expect } from 'vitest'
import { UserInfoSchema, PostLightSchema } from './schemas'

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
