import { describe, it, expect } from 'vitest'
import { useTagFilter } from './useTagFilter'

describe('useTagFilter', () => {
  it('matches everything when no tags are set', () => {
    const f = useTagFilter()
    expect(f.active.value).toBe(false)
    expect(f.matches(['foo', 'bar'])).toBe(true)
    expect(f.matches([])).toBe(true)
  })

  it('include: matches items with ANY included tag', () => {
    const f = useTagFilter()
    f.include.value = ['rust', 'vue']

    expect(f.matches(['rust'])).toBe(true)
    expect(f.matches(['vue', 'other'])).toBe(true)
    expect(f.matches(['python'])).toBe(false)
    expect(f.matches([])).toBe(false)
  })

  it('exclude: rejects items with ANY excluded tag', () => {
    const f = useTagFilter()
    f.exclude.value = ['spam', 'draft']

    expect(f.matches(['rust'])).toBe(true)
    expect(f.matches(['rust', 'spam'])).toBe(false)
    expect(f.matches(['draft'])).toBe(false)
    expect(f.matches([])).toBe(true)
  })

  it('include + exclude combined', () => {
    const f = useTagFilter()
    f.include.value = ['rust']
    f.exclude.value = ['draft']

    expect(f.matches(['rust'])).toBe(true)          // has include, no exclude
    expect(f.matches(['rust', 'draft'])).toBe(false) // has include but also excluded
    expect(f.matches(['python'])).toBe(false)        // no include match
    expect(f.matches([])).toBe(false)                // no include match
  })

  it('toggleInclude adds to include, removes from exclude', () => {
    const f = useTagFilter()
    f.exclude.value = ['rust']

    f.toggleInclude('rust')
    expect(f.include.value).toEqual(['rust'])
    expect(f.exclude.value).toEqual([])
  })

  it('toggleInclude removes if already included', () => {
    const f = useTagFilter()
    f.include.value = ['rust', 'vue']

    f.toggleInclude('rust')
    expect(f.include.value).toEqual(['vue'])
  })

  it('toggleExclude adds to exclude, removes from include', () => {
    const f = useTagFilter()
    f.include.value = ['rust']

    f.toggleExclude('rust')
    expect(f.exclude.value).toEqual(['rust'])
    expect(f.include.value).toEqual([])
  })

  it('toggleExclude removes if already excluded', () => {
    const f = useTagFilter()
    f.exclude.value = ['rust', 'vue']

    f.toggleExclude('rust')
    expect(f.exclude.value).toEqual(['vue'])
  })

  it('count reflects total active tags', () => {
    const f = useTagFilter()
    expect(f.count.value).toBe(0)

    f.include.value = ['a', 'b']
    f.exclude.value = ['c']
    expect(f.count.value).toBe(3)
  })

  it('clear resets everything', () => {
    const f = useTagFilter()
    f.include.value = ['a']
    f.exclude.value = ['b']

    f.clear()
    expect(f.include.value).toEqual([])
    expect(f.exclude.value).toEqual([])
    expect(f.active.value).toBe(false)
  })
})
