import { describe, expect, it } from 'vitest'
import { mediaSnippet } from './useEditorMedia'

describe('mediaSnippet', () => {
  it('writes a bare call when the library has no alt text or caption', () => {
    expect(mediaSnippet('/media/blog/cat.png')).toBe('#media("blog/cat.png")')
    expect(mediaSnippet('/media/blog/cat.png', { alt: '', caption: '' })).toBe('#media("blog/cat.png")')
    // A failed read gives null: nothing is copied.
    expect(mediaSnippet('/media/blog/cat.png', null)).toBe('#media("blog/cat.png")')
  })

  it('carries the library alt text and caption as escaped strings', () => {
    expect(mediaSnippet('/media/blog/cat.png', { alt: 'Say "hi"', caption: 'Mochi, 2025' }))
      .toBe('#media("blog/cat.png", alt: "Say \\"hi\\"", caption: "Mochi, 2025")')
    expect(mediaSnippet('/media/blog/cat.png', { alt: '', caption: 'Only' })).toBe('#media("blog/cat.png", caption: "Only")')
  })
})
