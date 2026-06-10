import { describe, it, expect } from 'vitest'
import { ref } from 'vue'
import { useLocalGraph } from './useLocalGraph'
import type { BacklinkRef } from '@/api/types'
import type { SlugInfo } from '@/editor/resolveWikilinksFrontend'

function makeSlugMap(entries: SlugInfo[]): Map<string, SlugInfo> {
  return new Map(entries.map(e => [e.slug, e]))
}

function makeBacklinks(items: Array<{ slug: string; title: string; category_slug: string }>): BacklinkRef[] {
  return items.map(i => ({ ...i, context_snippet: null }))
}

describe('useLocalGraph — empty inputs', () => {
  it('returns center node + empty neighbors when all inputs are empty', () => {
    const { data } = useLocalGraph({
      currentSlug: ref('my-note'),
      currentTitle: ref('My Note'),
      currentCategory: ref('notes'),
      backlinks: ref([]),
      forwardSlugs: ref([]),
      slugMap: ref(new Map()),
    })
    expect(data.value.center.slug).toBe('my-note')
    expect(data.value.center.title).toBe('My Note')
    expect(data.value.center.category_slug).toBe('notes')
    expect(data.value.center.resolved).toBe(true)
    expect(data.value.incoming).toHaveLength(0)
    expect(data.value.outgoing).toHaveLength(0)
    expect(data.value.mutual.size).toBe(0)
  })
})

describe('useLocalGraph — incoming only', () => {
  it('populates incoming from backlinks, outgoing stays empty', () => {
    const { data } = useLocalGraph({
      currentSlug: ref('my-note'),
      currentTitle: ref('My Note'),
      currentCategory: ref('notes'),
      backlinks: ref(makeBacklinks([
        { slug: 'note-a', title: 'Note A', category_slug: 'cat-a' },
        { slug: 'note-b', title: 'Note B', category_slug: 'cat-b' },
      ])),
      forwardSlugs: ref([]),
      slugMap: ref(new Map()),
    })
    expect(data.value.incoming).toHaveLength(2)
    expect(data.value.incoming[0]!.slug).toBe('note-a')
    expect(data.value.incoming[1]!.slug).toBe('note-b')
    expect(data.value.outgoing).toHaveLength(0)
    expect(data.value.mutual.size).toBe(0)
  })
})

describe('useLocalGraph — outgoing only', () => {
  it('populates outgoing from forwardSlugs, incoming stays empty', () => {
    const slugMap = makeSlugMap([
      { slug: 'note-x', title: 'Note X', category_slug: 'cat-x' },
    ])
    const { data } = useLocalGraph({
      currentSlug: ref('my-note'),
      currentTitle: ref('My Note'),
      currentCategory: ref('notes'),
      backlinks: ref([]),
      forwardSlugs: ref(['note-x']),
      slugMap: ref(slugMap),
    })
    expect(data.value.outgoing).toHaveLength(1)
    expect(data.value.outgoing[0]!.slug).toBe('note-x')
    expect(data.value.outgoing[0]!.title).toBe('Note X')
    expect(data.value.outgoing[0]!.resolved).toBe(true)
    expect(data.value.incoming).toHaveLength(0)
    expect(data.value.mutual.size).toBe(0)
  })
})

describe('useLocalGraph — mutual links', () => {
  it('marks slug as mutual when it appears in both incoming and outgoing', () => {
    const slugMap = makeSlugMap([
      { slug: 'shared', title: 'Shared Note', category_slug: 'cat' },
    ])
    const { data } = useLocalGraph({
      currentSlug: ref('my-note'),
      currentTitle: ref('My Note'),
      currentCategory: ref('notes'),
      backlinks: ref(makeBacklinks([
        { slug: 'shared', title: 'Shared Note', category_slug: 'cat' },
        { slug: 'only-in', title: 'Only In', category_slug: 'cat' },
      ])),
      forwardSlugs: ref(['shared', 'only-out']),
      slugMap: ref(slugMap),
    })
    expect(data.value.mutual.has('shared')).toBe(true)
    expect(data.value.mutual.has('only-in')).toBe(false)
    expect(data.value.mutual.has('only-out')).toBe(false)
    expect(data.value.mutual.size).toBe(1)
  })
})

describe('useLocalGraph — unresolved forward links', () => {
  it('marks outgoing as unresolved when slug not in slugMap, uses slug as title', () => {
    const { data } = useLocalGraph({
      currentSlug: ref('my-note'),
      currentTitle: ref('My Note'),
      currentCategory: ref('notes'),
      backlinks: ref([]),
      forwardSlugs: ref(['unknown-slug']),
      slugMap: ref(new Map()),
    })
    expect(data.value.outgoing).toHaveLength(1)
    expect(data.value.outgoing[0]!.resolved).toBe(false)
    expect(data.value.outgoing[0]!.title).toBe('unknown-slug')
    expect(data.value.outgoing[0]!.category_slug).toBe('')
  })
})

describe('useLocalGraph — reactivity', () => {
  it('recomputes when backlinks change', () => {
    const backlinks = ref<BacklinkRef[]>([])
    const { data } = useLocalGraph({
      currentSlug: ref('my-note'),
      currentTitle: ref('My Note'),
      currentCategory: ref('notes'),
      backlinks,
      forwardSlugs: ref([]),
      slugMap: ref(new Map()),
    })
    expect(data.value.incoming).toHaveLength(0)
    backlinks.value = makeBacklinks([{ slug: 'new-in', title: 'New In', category_slug: 'cat' }])
    expect(data.value.incoming).toHaveLength(1)
  })

  it('recomputes when forwardSlugs change', () => {
    const forwardSlugs = ref<string[]>([])
    const { data } = useLocalGraph({
      currentSlug: ref('my-note'),
      currentTitle: ref('My Note'),
      currentCategory: ref('notes'),
      backlinks: ref([]),
      forwardSlugs,
      slugMap: ref(new Map()),
    })
    expect(data.value.outgoing).toHaveLength(0)
    forwardSlugs.value = ['note-new']
    expect(data.value.outgoing).toHaveLength(1)
    expect(data.value.outgoing[0]!.resolved).toBe(false)
  })
})
