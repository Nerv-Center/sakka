import { describe, it, expect } from 'vitest'
import { TYPST_INSERTIONS, wrapSelection } from './typstInsertions'

describe('typstInsertions', () => {
  it('bold wraps selection in *...*', () => {
    expect(wrapSelection('text', '*')).toBe('*text*')
  })

  it('italic wraps selection in _..._', () => {
    expect(wrapSelection('text', '_')).toBe('_text_')
  })

  it('heading 1 inserts "= " prefix at line start', () => {
    const fn = TYPST_INSERTIONS.find(x => x.id === 'h1')!
    expect(fn.atLineStart).toBe(true)
    expect(fn.prefix).toBe('= ')
  })

  it('media has a placeholder', () => {
    const fn = TYPST_INSERTIONS.find(x => x.id === 'media')!
    expect(fn.snippet).toContain('#media(')
  })

  it('exposes group taxonomy (format/structure/insert/more)', () => {
    const groups = new Set(TYPST_INSERTIONS.map(x => x.group))
    expect(groups).toContain('format')
    expect(groups).toContain('structure')
    expect(groups).toContain('insert')
    expect(groups).toContain('more')
  })
})
