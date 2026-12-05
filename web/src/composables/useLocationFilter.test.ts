import { describe, it, expect } from 'vitest'
import { ref, nextTick } from 'vue'
import { useLocationFilter } from './useLocationFilter'
import { railSpaces } from '@/kanri/rail-spaces'

interface Item { space: string; category: string; title: string }

const items = ref<Item[]>([
  { space: 'blog', category: 'tech', title: 'Post 1' },
  { space: 'blog', category: 'life', title: 'Post 2' },
  { space: 'blog', category: 'tech', title: 'Post 3' },
  { space: 'wiki', category: 'guides', title: 'Post 4' },
  { space: 'wiki', category: 'reference', title: 'Post 5' },
  { space: 'notes', category: 'daily', title: 'Post 6' },
])

describe('useLocationFilter', () => {
  it('matches everything when no filter is set', () => {
    const f = useLocationFilter(items, i => i.space, i => i.category)
    expect(f.active.value).toBe(false)
    expect(items.value.every(i => f.matches(i))).toBe(true)
  })

  it('derives sorted unique space options', () => {
    const f = useLocationFilter(items, i => i.space, i => i.category)
    expect(f.spaceOptions.value.map(o => o.slug)).toEqual(['blog', 'notes', 'wiki'])
  })

  it('sorts option names in the UI language, not by code point', () => {
    const names = ref<Item[]>([
      { space: 'zeta', category: 'x', title: '' },
      { space: 'alpha', category: 'x', title: '' },
      { space: 'emile', category: 'x', title: '' },
    ])
    const label: Record<string, string> = { zeta: 'Zeta', alpha: 'alpha', emile: 'Émile' }
    const f = useLocationFilter(names, i => i.space, i => i.category, { space: slug => label[slug]! })
    expect(f.spaceOptions.value.map(o => o.name)).toEqual(['alpha', 'Émile', 'Zeta'])
  })

  it('orders spaces the same as the space rail', () => {
    const spaces = [
      { slug: 's10', name: 'Space 10' }, { slug: 's2', name: 'Space 2' }, { slug: 's1', name: 'space 1' },
      { slug: 'emile', name: 'Émile' }, { slug: 'same-b', name: 'Same' }, { slug: 'same-a', name: 'Same' },
    ]
    const rows = ref<Item[]>(spaces.map(s => ({ space: s.slug, category: 'x', title: '' })))
    const name = (slug: string) => spaces.find(s => s.slug === slug)!.name
    const f = useLocationFilter(rows, i => i.space, i => i.category, { space: name })
    expect(f.spaceOptions.value.map(o => o.slug)).toEqual(railSpaces(spaces, null, spaces.length, 'en'))
  })

  it('derives category options for selected space', () => {
    const f = useLocationFilter(items, i => i.space, i => i.category)
    expect(f.categoryOptions.value).toEqual([]) // no space selected

    f.space.value = 'blog'
    expect(f.categoryOptions.value.map(o => o.slug)).toEqual(['life', 'tech'])

    f.space.value = 'wiki'
    expect(f.categoryOptions.value.map(o => o.slug)).toEqual(['guides', 'reference'])

    f.space.value = 'notes'
    expect(f.categoryOptions.value.map(o => o.slug)).toEqual(['daily'])
  })

  it('filters by space', () => {
    const f = useLocationFilter(items, i => i.space, i => i.category)
    f.space.value = 'wiki'

    const matched = items.value.filter(i => f.matches(i))
    expect(matched.map(i => i.title)).toEqual(['Post 4', 'Post 5'])
    expect(f.active.value).toBe(true)
  })

  it('filters by space + categories', () => {
    const f = useLocationFilter(items, i => i.space, i => i.category)
    f.space.value = 'blog'
    f.categories.value = ['tech']

    const matched = items.value.filter(i => f.matches(i))
    expect(matched.map(i => i.title)).toEqual(['Post 1', 'Post 3'])
  })

  it('resets categories when space changes', async () => {
    const f = useLocationFilter(items, i => i.space, i => i.category)
    f.space.value = 'blog'
    f.categories.value = ['tech']

    f.space.value = 'wiki'
    await nextTick()
    expect(f.categories.value).toEqual([])
  })

  it('clear resets everything', () => {
    const f = useLocationFilter(items, i => i.space, i => i.category)
    f.space.value = 'blog'
    f.categories.value = ['tech']

    f.clear()
    expect(f.space.value).toBe('')
    expect(f.categories.value).toEqual([])
    expect(f.active.value).toBe(false)
  })

  it('updates options reactively when items change', () => {
    const dynamic = ref<Item[]>([{ space: 'a', category: 'x', title: 'T1' }])
    const f = useLocationFilter(dynamic, i => i.space, i => i.category)
    expect(f.spaceOptions.value.map(o => o.slug)).toEqual(['a'])

    dynamic.value = [...dynamic.value, { space: 'b', category: 'y', title: 'T2' }]
    expect(f.spaceOptions.value.map(o => o.slug)).toEqual(['a', 'b'])
  })
  describe('with display labels', () => {
    const names: Record<string, string> = { blog: 'Zeta blog', wiki: 'Alpha wiki', notes: 'Notes' }
    const catNames: Record<string, string> = { 'blog/tech': 'Technology', 'blog/life': 'Always life' }
    const labels = {
      space: (slug: string) => names[slug] ?? slug,
      category: (space: string, slug: string) => catNames[`${space}/${slug}`] ?? slug,
    }

    it('names space options with the label and sorts by name, keeping the slug', () => {
      const f = useLocationFilter(items, i => i.space, i => i.category, labels)
      expect(f.spaceOptions.value).toEqual([
        { name: 'Alpha wiki', slug: 'wiki' },
        { name: 'Notes', slug: 'notes' },
        { name: 'Zeta blog', slug: 'blog' },
      ])
    })

    it('names category options with the label, sorts by name, and falls back to the slug', () => {
      const f = useLocationFilter(items, i => i.space, i => i.category, labels)
      f.space.value = 'blog'
      expect(f.categoryOptions.value).toEqual([
        { name: 'Always life', slug: 'life' },
        { name: 'Technology', slug: 'tech' },
      ])
      f.space.value = 'wiki'
      expect(f.categoryOptions.value).toEqual([
        { name: 'guides', slug: 'guides' },
        { name: 'reference', slug: 'reference' },
      ])
    })

    it('still filters by slug', () => {
      const f = useLocationFilter(items, i => i.space, i => i.category, labels)
      f.space.value = 'blog'
      f.categories.value = ['tech']
      expect(items.value.filter(i => f.matches(i)).map(i => i.title)).toEqual(['Post 1', 'Post 3'])
    })
  })
})
