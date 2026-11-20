import { describe, it, expect } from 'vitest'
import { changedWords, countWords } from './word-count'

describe('countWords', () => {
  it('returns 0 for empty / whitespace input', () => {
    expect(countWords('')).toBe(0)
    expect(countWords('   ')).toBe(0)
    expect(countWords('\n\n\t')).toBe(0)
  })

  it('counts plain prose', () => {
    expect(countWords('hello world')).toBe(2)
    expect(countWords('The quick brown fox jumps over the lazy dog')).toBe(9)
  })

  it('does not count standalone punctuation as words', () => {
    expect(countWords('hello , world')).toBe(2)
    expect(countWords('one - two')).toBe(2)
    expect(countWords('--- --- ---')).toBe(0)
  })

  it('strips Typst heading markers', () => {
    expect(countWords('= Heading\nBody text here')).toBe(4)
    expect(countWords('== Heading\n=== Sub\nbody')).toBe(3)
  })

  it('strips Typst list markers', () => {
    expect(countWords('- item one\n- item two\n+ item three')).toBe(6)
  })

  it('strips Typst function calls', () => {
    // #strike[crossed] and #link("url")[label] — the keep-bracket content
    // is a future refinement; for now we conservatively drop the # name +
    // args, which is what was being miscounted before.
    expect(countWords('Plain #strike[crossed] text')).toBe(3)
    expect(countWords('A #link("https://example.com")[link] here')).toBe(3)
  })

  it('drops fenced code blocks', () => {
    const text = 'before\n```\nlet x = 1\nlet y = 2\n```\nafter'
    expect(countWords(text)).toBe(2) // before, after
  })

  it('drops inline code', () => {
    expect(countWords('use `x = 1` syntax')).toBe(2) // use, syntax
  })

  it('drops inline math', () => {
    expect(countWords('Einstein wrote $E = mc^2$ once')).toBe(3)
  })

  it('drops URLs', () => {
    expect(countWords('see https://example.com/page for details')).toBe(3)
  })

  it('counts numbers as words when standalone', () => {
    expect(countWords('I have 5 apples')).toBe(4)
  })

  it('treats hyphenated compounds as one word', () => {
    expect(countWords('state-of-the-art technology')).toBe(2)
  })

  it('treats contractions as one word', () => {
    expect(countWords("don't worry about it")).toBe(4)
  })

  it('counts non-Latin scripts', () => {
    expect(countWords('héllo wörld')).toBe(2)
    expect(countWords('日本語 の テスト')).toBe(3)
    expect(countWords('Привет мир')).toBe(2)
  })

  it('handles a mixed Typst document', () => {
    const text = `
= Title

Some intro paragraph with #strike[crossed] words.

== Section

- first item
- second item

\`\`\`rust
let x = 5;
\`\`\`

A line with $a = b + c$ math and a #link("u")[hyperlink].
`
    // Expected words (the bracketed labels of #strike[..] and #link[..]
    // ARE words in the rendered output — we keep them):
    //   Title
    //   Some, intro, paragraph, with, crossed, words
    //   Section
    //   first, item, second, item
    //   A, line, with, math, and, a, hyperlink
    // = 1 + 6 + 1 + 4 + 7 = 19
    expect(countWords(text)).toBe(19)
  })

  it('is not fooled by the old naive splitter regression case', () => {
    // The old counter would have counted '==', '===', '-', etc as words.
    // For "= H\n== S\n=== SS\n- a\n- b" the naive count was 10; correct is 5.
    expect(countWords('= H\n== S\n=== SS\n- a\n- b')).toBe(5)
  })

  it('leaves out import statements, such as the sakka.typ import pictures need', () => {
    expect(countWords('#import "sakka.typ": media')).toBe(0)
    expect(countWords('#import "sakka.typ": media\n\nHello world')).toBe(2)
    expect(countWords('Intro\n\n#import "sakka.typ": media, youtube\n\nHello world')).toBe(3)
    expect(countWords('#import "@preview/cetz:0.3.1": (\n  canvas,\n  draw,\n)\n\nHello world')).toBe(2)
  })
})

describe('changedWords', () => {
  it('counts the words added and removed between two texts', () => {
    expect(changedWords('By seven the hall was full.', 'By seven the auction hall was full. Cod went first.')).toEqual({ added: 4, removed: 0 })
    expect(changedWords('The boats came in before six.', 'The ships came in at six.')).toEqual({ added: 2, removed: 2 })
  })

  it('counts every word of a text that was never saved as added', () => {
    expect(changedWords('', 'The boats came in before six.')).toEqual({ added: 6, removed: 0 })
  })

  it('counts words as the word count does, so Typst markup and line breaks are not words', () => {
    expect(changedWords('= Harbour\n\nCod went first', '= Harbour\nCod   went\nfirst #strike[today]')).toEqual({ added: 1, removed: 0 })
  })

  it('finds no change between equal texts', () => {
    expect(changedWords('Hello world', 'Hello world')).toEqual({ added: 0, removed: 0 })
  })
})
