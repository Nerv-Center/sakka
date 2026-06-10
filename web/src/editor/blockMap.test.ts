// @vitest-environment happy-dom
import { describe, it, expect } from 'vitest'
import { buildBlockMap, injectBlockAttrs, type SourceBlock } from './blockMap'

describe('buildBlockMap', () => {
  it('detects headings', () => {
    const blocks = buildBlockMap('= Hello\n\nSome text.\n\n== Subheading')
    expect(blocks).toHaveLength(3)
    expect(blocks[0]).toMatchObject({ type: 'heading', startLine: 1, endLine: 1 })
    expect(blocks[1]).toMatchObject({ type: 'paragraph', startLine: 3, endLine: 3 })
    expect(blocks[2]).toMatchObject({ type: 'heading', startLine: 5, endLine: 5 })
  })

  it('skips preamble at top (#import, #let, #set, #show)', () => {
    const src = `#import "sakka.typ": media, spoiler
#set document(date: datetime(year: 2026))

= First heading

Paragraph.`
    const blocks = buildBlockMap(src)
    expect(blocks[0]).toMatchObject({ type: 'heading', startLine: 4 })
    expect(blocks[1]).toMatchObject({ type: 'paragraph', startLine: 6 })
    // No block for the import/set lines
    expect(blocks).toHaveLength(2)
  })

  it('detects single-line function calls', () => {
    const blocks = buildBlockMap('= Title\n\n#media("photo.jpg")\n\nText.')
    expect(blocks[1]).toMatchObject({ type: 'function-call', startLine: 3, endLine: 3 })
  })

  it('detects multi-line function calls with bracket matching', () => {
    const src = `= Title

#carousel(
  media("a.jpg"),
  media("b.jpg"),
  media("c.jpg"),
)

Some text.`
    const blocks = buildBlockMap(src)
    expect(blocks[1]).toMatchObject({
      type: 'function-call',
      startLine: 3,
      endLine: 7,
    })
    expect(blocks[2]).toMatchObject({ type: 'paragraph', startLine: 9 })
  })

  it('handles nested function calls as one block', () => {
    const src = `#figure(
  media("photo.jpg"),
  caption: [
    A scenic view
    of the mountains.
  ],
)`
    const blocks = buildBlockMap(src)
    expect(blocks).toHaveLength(1)
    expect(blocks[0]).toMatchObject({
      type: 'function-call',
      startLine: 1,
      endLine: 7,
    })
  })

  it('detects raw blocks (triple backtick fences)', () => {
    const src = "= Code\n\n```rust\nfn main() {\n  println!(\"hello\");\n}\n```\n\nAfter."
    const blocks = buildBlockMap(src)
    expect(blocks[1]).toMatchObject({ type: 'raw-block', startLine: 3, endLine: 7 })
    expect(blocks[2]).toMatchObject({ type: 'paragraph', startLine: 9 })
  })

  it('detects lists', () => {
    const src = `= Shopping

- Apples
- Bananas
- Oranges

Done.`
    const blocks = buildBlockMap(src)
    expect(blocks[1]).toMatchObject({ type: 'list', startLine: 3, endLine: 5 })
    expect(blocks[2]).toMatchObject({ type: 'paragraph', startLine: 7 })
  })

  it('detects numbered lists', () => {
    const blocks = buildBlockMap('1. First\n2. Second\n3. Third')
    expect(blocks).toHaveLength(1)
    expect(blocks[0]).toMatchObject({ type: 'list', startLine: 1, endLine: 3 })
  })

  it('detects horizontal rules', () => {
    const blocks = buildBlockMap('Text above.\n\n---\n\nText below.')
    expect(blocks[1]).toMatchObject({ type: 'hr', startLine: 3, endLine: 3 })
  })

  it('handles multi-line paragraphs (no blank line = one paragraph)', () => {
    const src = `This is a long
paragraph that spans
multiple lines.

New paragraph.`
    const blocks = buildBlockMap(src)
    expect(blocks).toHaveLength(2)
    expect(blocks[0]).toMatchObject({ type: 'paragraph', startLine: 1, endLine: 3 })
    expect(blocks[1]).toMatchObject({ type: 'paragraph', startLine: 5, endLine: 5 })
  })

  it('handles spoiler with content block', () => {
    const src = `#spoiler(style: "mosaic")[
  #media("secret.jpg", width: 50%)
]`
    const blocks = buildBlockMap(src)
    expect(blocks).toHaveLength(1)
    expect(blocks[0]).toMatchObject({ type: 'function-call', startLine: 1, endLine: 3 })
  })

  it('assigns sequential indices', () => {
    const src = '= A\n\nText.\n\n= B\n\nMore text.'
    const blocks = buildBlockMap(src)
    expect(blocks.map(b => b.index)).toEqual([0, 1, 2, 3])
  })

  it('returns empty array for empty source', () => {
    expect(buildBlockMap('')).toEqual([])
  })

  it('returns empty array for preamble-only source', () => {
    expect(buildBlockMap('#import "sakka.typ": media\n#set document()')).toEqual([])
  })

  it('handles strings with brackets inside function calls', () => {
    const src = '#media("image (1).jpg", alt: "A [nice] photo")'
    const blocks = buildBlockMap(src)
    expect(blocks).toHaveLength(1)
    expect(blocks[0]).toMatchObject({ type: 'function-call', startLine: 1, endLine: 1 })
  })
})

describe('injectBlockAttrs', () => {
  it('injects data-src-block on sequential block elements', () => {
    const container = document.createElement('div')
    container.innerHTML = '<h1>Title</h1><p>Body text.</p><h2>Sub</h2>'
    const blocks: SourceBlock[] = [
      { index: 0, startLine: 1, endLine: 1, type: 'heading' },
      { index: 1, startLine: 3, endLine: 3, type: 'paragraph' },
      { index: 2, startLine: 5, endLine: 5, type: 'heading' },
    ]

    injectBlockAttrs(container, blocks)

    expect(container.querySelector('h1')?.getAttribute('data-src-block')).toBe('0')
    expect(container.querySelector('p')?.getAttribute('data-src-block')).toBe('1')
    expect(container.querySelector('h2')?.getAttribute('data-src-block')).toBe('2')
  })

  it('handles more blocks than HTML elements gracefully', () => {
    const container = document.createElement('div')
    container.innerHTML = '<h1>Title</h1>'
    const blocks: SourceBlock[] = [
      { index: 0, startLine: 1, endLine: 1, type: 'heading' },
      { index: 1, startLine: 3, endLine: 3, type: 'paragraph' },
    ]

    // Should not throw
    injectBlockAttrs(container, blocks)
    expect(container.querySelector('h1')?.getAttribute('data-src-block')).toBe('0')
  })

  it('handles more HTML elements than blocks gracefully', () => {
    const container = document.createElement('div')
    container.innerHTML = '<h1>A</h1><p>B</p><p>C</p>'
    const blocks: SourceBlock[] = [
      { index: 0, startLine: 1, endLine: 1, type: 'heading' },
    ]

    injectBlockAttrs(container, blocks)
    expect(container.querySelector('h1')?.getAttribute('data-src-block')).toBe('0')
    // Extra p's should have no attribute
    const ps = container.querySelectorAll('p')
    expect(ps[0]!.getAttribute('data-src-block')).toBeNull()
  })

  it('skips non-block inline children', () => {
    const container = document.createElement('div')
    container.innerHTML = '<h1>Title</h1><span>inline</span><p>Paragraph</p>'
    const blocks: SourceBlock[] = [
      { index: 0, startLine: 1, endLine: 1, type: 'heading' },
      { index: 1, startLine: 3, endLine: 3, type: 'paragraph' },
    ]

    injectBlockAttrs(container, blocks)
    expect(container.querySelector('h1')?.getAttribute('data-src-block')).toBe('0')
    expect(container.querySelector('span')?.getAttribute('data-src-block')).toBeNull()
    expect(container.querySelector('p')?.getAttribute('data-src-block')).toBe('1')
  })

  it('does nothing with empty blocks array', () => {
    const container = document.createElement('div')
    container.innerHTML = '<h1>Title</h1>'
    injectBlockAttrs(container, [])
    expect(container.querySelector('h1')?.getAttribute('data-src-block')).toBeNull()
  })
})
