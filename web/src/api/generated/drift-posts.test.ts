// Drift tests for the posts/categories/trash/tags domain's GENERATED API
// contracts. Same pattern as drift.test.ts: these assert the failure modes a
// hand-written validation layer would have caught (missing field, retyped
// field, malformed nested object, additive forward-compat) - now against the
// schemas generated from the Rust structs.
//
// Note: plain Option<T> fields are optional in the generated contract
// (schemars models serde's deserialization laxity), so missing-field
// rejection is only asserted for genuinely-required fields.
import { describe, it, expect } from 'vitest'
import { Value } from '@sinclair/typebox/value'
import {
  PostEntry, PostInfo, CategoryInfo, TrashedPost, ContributorsResponse,
  BacklinkRef, TagInfo, CategoryDeleteResponse,
} from './index'

describe('PostInfo (/api/spaces/{s}/{c}/posts, createPost, updatePost)', () => {
  const valid = {
    slug: 's', title: 'T', date: 'd', tags: ['rust'], summary: 'sum',
    draft: false, content_type: 'post', publish_at: null, visibility: 'public',
    sticky: false, parent_category: null, parent_slug: null, license: null,
    cover: null, modified: 1700000000, last_editor: null,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(PostInfo, valid)).toBe(true)
  })
  it('rejects the content_type drift the hand-written layer used to miss', () => {
    const { content_type: _c, ...drifted } = valid
    expect(Value.Check(PostInfo, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PostInfo, { ...valid, tags: 'rust' })).toBe(false)
  })
  it('accepts only public, unlisted and private as the visibility', () => {
    for (const visibility of ['public', 'unlisted', 'private']) {
      expect(Value.Check(PostInfo, { ...valid, visibility })).toBe(true)
    }
    for (const visibility of ['', 'Private', 'members']) {
      expect(Value.Check(PostInfo, { ...valid, visibility })).toBe(false)
    }
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(PostInfo, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('PostEntry (listAllPosts, listEverySpacePost, listEveryReadablePost, movePost)', () => {
  const valid = {
    slug: 's', title: 'T', date: 'd', tags: [], summary: null, draft: false,
    content_type: 'post', visibility: 'public', sticky: false,
    space: 'blog', category: 'general',
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(PostEntry, valid)).toBe(true)
  })
  it('rejects a missing required field (space/category are not PostInfo fields)', () => {
    const { category: _c, ...drifted } = valid
    expect(Value.Check(PostEntry, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(PostEntry, { ...valid, space: 42 })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(PostEntry, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('CategoryInfo (/api/spaces/{s}/categories)', () => {
  const valid = {
    slug: 'general', name: 'General', description: null, icon: null,
    color: null, post_count: 3,
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(CategoryInfo, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { post_count: _p, ...drifted } = valid
    expect(Value.Check(CategoryInfo, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(CategoryInfo, { ...valid, post_count: 'three' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(CategoryInfo, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('TrashedPost (/api/trash, restorePost)', () => {
  const valid = {
    slug: 's', title: 'T', date: 'd', tags: [], summary: null, draft: false,
    space: 'blog', category: 'general', deleted_at: '2026-07-01T00:00:00Z',
  }
  it('accepts a complete payload', () => {
    expect(Value.Check(TrashedPost, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { deleted_at: _d, ...drifted } = valid
    expect(Value.Check(TrashedPost, drifted)).toBe(false)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(TrashedPost, { ...valid, tags: 'x' })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(TrashedPost, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

describe('ContributorsResponse (fetchContributors)', () => {
  const contributor = {
    identity: 'alice@localhost', user_id: 1, display_name: 'Alice',
    edit_count: 3, last_seen: 1700000000, is_local: true,
  }
  const valid = { contributors: [contributor], last_editor: contributor }
  it('accepts a complete payload', () => {
    expect(Value.Check(ContributorsResponse, valid)).toBe(true)
  })
  it('rejects a missing required field', () => {
    const { contributors: _c, ...drifted } = valid
    expect(Value.Check(ContributorsResponse, drifted)).toBe(false)
  })
  it('rejects a malformed nested contributor (the TypeBox fidelity win)', () => {
    expect(Value.Check(ContributorsResponse, {
      ...valid,
      contributors: [{ ...contributor, edit_count: 'three' }],
    })).toBe(false)
  })
  it('accepts an additive backend field (forward-compatible)', () => {
    expect(Value.Check(ContributorsResponse, { ...valid, new_backend_field: 42 })).toBe(true)
  })
})

// ── Flat/trivial shapes — slim pairs (accept-complete + reject-retyped). ──

describe('BacklinkRef (getBacklinks)', () => {
  const valid = { slug: 's', title: 'T', category_slug: 'c', context_snippet: 'a snippet' }
  it('accepts a complete payload', () => {
    expect(Value.Check(BacklinkRef, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(BacklinkRef, { ...valid, title: 42 })).toBe(false)
  })
})

describe('TagInfo (/api/tags)', () => {
  const valid = { name: 'rust', count: 3 }
  it('accepts a complete payload', () => {
    expect(Value.Check(TagInfo, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(TagInfo, { ...valid, count: '3' })).toBe(false)
  })
})

describe('CategoryDeleteResponse (deleteCategory)', () => {
  const valid = { deleted: 'old-cat', moved_to_target: 2, moved_to_general: 1 }
  it('accepts a complete payload', () => {
    expect(Value.Check(CategoryDeleteResponse, valid)).toBe(true)
  })
  it('rejects a retyped field', () => {
    expect(Value.Check(CategoryDeleteResponse, { ...valid, moved_to_target: '2' })).toBe(false)
  })
})
