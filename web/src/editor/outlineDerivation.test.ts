import { describe, it, expect } from 'vitest'
import { deriveOutline } from './outlineDerivation'

describe('deriveOutline', () => {
  it('extracts level 1, 2, 3 headings', () => {
    const body = `
= H1
content
== H2
== Another H2
=== H3
`
    const items = deriveOutline(body)
    expect(items).toEqual([
      { level: 1, text: 'H1', line: 2 },
      { level: 2, text: 'H2', line: 4 },
      { level: 2, text: 'Another H2', line: 5 },
      { level: 3, text: 'H3', line: 6 },
    ])
  })

  it('ignores headings inside code blocks', () => {
    const body = '```\n= not a heading\n```\n= real heading'
    const items = deriveOutline(body)
    expect(items).toHaveLength(1)
    expect(items[0]!.text).toBe('real heading')
  })

  it('returns empty array for body without headings', () => {
    expect(deriveOutline('just text')).toEqual([])
  })

  it('extracts heading levels 4 through 6 (Typst supports = .. ======)', () => {
    const body = '==== H4\n===== H5\n====== H6'
    const items = deriveOutline(body)
    expect(items).toEqual([
      { level: 4, text: 'H4', line: 1 },
      { level: 5, text: 'H5', line: 2 },
      { level: 6, text: 'H6', line: 3 },
    ])
  })

  it('ignores deeper-than-6 = sequences (not valid Typst headings)', () => {
    const body = '======= ignored\n= valid'
    const items = deriveOutline(body)
    expect(items).toEqual([
      { level: 1, text: 'valid', line: 2 },
    ])
  })
})
