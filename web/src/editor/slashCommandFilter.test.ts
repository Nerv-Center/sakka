import { describe, it, expect } from 'vitest'
import { filterSlashItems } from './slashCommandFilter'
import { TYPST_INSERTIONS } from './typstInsertions'

describe('filterSlashItems', () => {
  it('returns Insert + Structure groups (no Format) when query is empty', () => {
    const items = filterSlashItems(TYPST_INSERTIONS, '')
    const groups = new Set(items.map(i => i.group))
    expect(groups).not.toContain('format')
    expect(groups.has('insert') || groups.has('structure')).toBe(true)
  })

  it('filters by id prefix', () => {
    const items = filterSlashItems(TYPST_INSERTIONS, 'h1')
    expect(items.map(i => i.id)).toContain('h1')
    expect(items.map(i => i.id)).not.toContain('h2')
  })

  it('filters by label substring (case-insensitive)', () => {
    const items = filterSlashItems(TYPST_INSERTIONS, 'list')
    const ids = items.map(i => i.id)
    expect(ids).toContain('ul')
    expect(ids).toContain('ol')
  })

  it('includes "more" group items', () => {
    const items = filterSlashItems(TYPST_INSERTIONS, 'carousel')
    expect(items.map(i => i.id)).toContain('carousel')
  })
})
