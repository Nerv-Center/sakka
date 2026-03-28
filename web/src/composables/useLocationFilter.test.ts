import { describe, it, expect } from 'vitest'
import { ref, nextTick } from 'vue'
import { useLocationFilter } from './useLocationFilter'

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
})
