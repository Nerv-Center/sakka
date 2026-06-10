import { describe, it, expect, beforeEach, vi } from 'vitest'
import { ref } from 'vue'
import { useWikiHierarchy } from './useWikiHierarchy'
import type { PostLight } from '@/api/types'

// Mock the cache module
const mockNotes = ref<PostLight[]>([])
vi.mock('./useSpaceNotesCache', () => ({
  useSpaceNotesCache: () => ({ notes: mockNotes, refresh: vi.fn() }),
}))

function p(slug: string, category: string, parent?: [string, string]): PostLight {
  return {
    slug,
    title: slug,
    category_slug: category,
    updated_at: 0,
    tags: [],
    parent_category: parent?.[0] ?? null,
    parent_slug:     parent?.[1] ?? null,
  }
}

beforeEach(() => {
  mockNotes.value = []
})

describe('useWikiHierarchy.ancestors', () => {
  it('returns root → current chain for a nested post', () => {
    mockNotes.value = [
      p('overview', 'reference'),
      p('api', 'reference', ['reference', 'overview']),
      p('auth', 'reference', ['reference', 'api']),
    ]
    const { ancestors } = useWikiHierarchy(ref('docs'))
    const chain = ancestors('reference', 'auth').value
    expect(chain.map(c => c.slug)).toEqual(['overview', 'api', 'auth'])
  })

  it('returns single entry for a top-level post', () => {
    mockNotes.value = [p('orphan', 'general')]
    const { ancestors } = useWikiHierarchy(ref('docs'))
    expect(ancestors('general', 'orphan').value.map(c => c.slug)).toEqual(['orphan'])
  })

  it('caps at 32 hops to defend against cycles', () => {
    mockNotes.value = [
      p('a', 'g', ['g', 'b']),
      p('b', 'g', ['g', 'a']),  // cycle a→b→a
    ]
    const { ancestors } = useWikiHierarchy(ref('x'))
    const chain = ancestors('g', 'a').value
    expect(chain.length).toBeLessThanOrEqual(32)
  })

  it('stops at a missing parent', () => {
    mockNotes.value = [p('orphan', 'g', ['g', 'ghost'])]  // ghost does not exist
    const { ancestors } = useWikiHierarchy(ref('x'))
    const chain = ancestors('g', 'orphan').value
    expect(chain.map(c => c.slug)).toEqual(['orphan'])
  })
})

describe('useWikiHierarchy.children', () => {
  it('returns posts whose parent matches', () => {
    mockNotes.value = [
      p('api', 'reference'),
      p('auth', 'reference', ['reference', 'api']),
      p('users', 'reference', ['reference', 'api']),
      p('other', 'reference'),
    ]
    const { children } = useWikiHierarchy(ref('docs'))
    const kids = children('reference', 'api').value.map(c => c.slug).sort()
    expect(kids).toEqual(['auth', 'users'])
  })

  it('returns empty array when no children match', () => {
    mockNotes.value = [p('orphan', 'general')]
    const { children } = useWikiHierarchy(ref('docs'))
    expect(children('general', 'orphan').value).toEqual([])
  })
})

describe('useWikiHierarchy.rootPosts', () => {
  it('returns posts with no parent', () => {
    mockNotes.value = [
      p('api', 'reference'),
      p('auth', 'reference', ['reference', 'api']),
      p('other', 'reference'),
    ]
    const { rootPosts } = useWikiHierarchy(ref('docs'))
    expect(rootPosts.value.map(c => c.slug).sort()).toEqual(['api', 'other'])
  })
})

describe('useWikiHierarchy.tree', () => {
  it('builds a nested tree rooted at top-level posts', () => {
    mockNotes.value = [
      p('api', 'reference'),
      p('auth', 'reference', ['reference', 'api']),
      p('users', 'reference', ['reference', 'api']),
      p('login', 'reference', ['reference', 'auth']),  // grandchild
    ]
    const { tree } = useWikiHierarchy(ref('docs'))
    const t = tree.value
    expect(t.length).toBe(1)               // one root: api
    expect(t[0]!.post.slug).toBe('api')
    expect(t[0]!.children.length).toBe(2)   // auth + users
    const auth = t[0]!.children.find(c => c.post.slug === 'auth')!
    expect(auth.children.length).toBe(1)   // login
    expect(auth.children[0]!.post.slug).toBe('login')
  })

  it('returns empty array for an empty space', () => {
    mockNotes.value = []
    const { tree } = useWikiHierarchy(ref('docs'))
    expect(tree.value).toEqual([])
  })
})
