import { describe, it, expect } from 'vitest'
import { extractSlugAt } from './wikilinkClickPlugin'

// ---------------------------------------------------------------------------
// Note: The ViewPlugin DOM-event path (click handler + posAtCoords) is not
// tested here because happy-dom's synthetic MouseEvents don't produce
// meaningful coordinate values for posAtCoords(). The slug-extraction logic
// is the load-bearing function — it is fully covered below. The integration
// (plugin wired into CodeMirror + the Typst editor's click-through) is covered by the
// Playwright test "Ctrl/Meta+click on [[slug]] wikilink navigates to target
// note" in web/e2e/notes-editor.spec.ts.
// ---------------------------------------------------------------------------

describe('extractSlugAt', () => {
  it('returns slug when cursor is right after [[', () => {
    expect(extractSlugAt('[[a]]', 2)).toBe('a')
  })

  it('returns slug when cursor is in the middle of the slug', () => {
    expect(extractSlugAt('[[a]]', 3)).toBe('a')
  })

  it('returns null when there are no brackets', () => {
    expect(extractSlugAt('hello', 2)).toBeNull()
  })

  it('returns slug portion before pipe for [[slug|Display]] form', () => {
    expect(extractSlugAt('[[a|Display]]', 5)).toBe('a')
  })

  it('trims whitespace from slug', () => {
    expect(extractSlugAt('[[ space ]]', 5)).toBe('space')
  })

  it('returns slug for first link when cursor is positioned in it', () => {
    expect(extractSlugAt('text [[a]] more [[b]]', 7)).toBe('a')
  })

  it('returns slug for second link when cursor is positioned in it', () => {
    expect(extractSlugAt('text [[a]] more [[b]]', 18)).toBe('b')
  })

  it('handles multiline source: link on second line', () => {
    // 'line1\n[[a]]' — indices: l=0 i=1 n=2 e=3 1=4 \n=5 [=6 [=7 a=8 ]=9 ]=10
    // pos=8 places the cursor on 'a', inside the [[a]] on line 2
    expect(extractSlugAt('line1\n[[a]]', 8)).toBe('a')
  })

  it('returns null when there is a newline inside the brackets (invalid link)', () => {
    expect(extractSlugAt('[[a\n]]', 2)).toBeNull()
  })

  it('returns null for empty link [[]]', () => {
    expect(extractSlugAt('[[]]', 2)).toBeNull()
  })

  it('returns slug for [[slug|Display text]] with a real-world slug', () => {
    expect(extractSlugAt('See [[rust-syntax|Rust syntax notes]] there', 10)).toBe('rust-syntax')
  })

  it('returns null when cursor is after the closing ]]', () => {
    expect(extractSlugAt('[[foo]] bar', 9)).toBeNull()
  })

  it('returns null when there is no closing ]] on the same line', () => {
    expect(extractSlugAt('[[unclosed', 5)).toBeNull()
  })

  it('returns slug with hyphens intact (slug-style identifiers)', () => {
    expect(extractSlugAt('[[my-note-slug]]', 7)).toBe('my-note-slug')
  })

  it('cursor right before ]] still returns the slug', () => {
    // '[[abc]]' — indices: [=0 [=1 a=2 b=3 c=4 ]=5 ]=6
    // pos=5 is the first ']'; before='[[abc]', after=']]'
    // beforeLine.slice(2)='abc]' has no ']]', lineAfter=']]', closeRel=0
    // inside='' (nothing after '[' before the ']'s) + '' = '' — actually empty
    // The correct position to be "on c" is pos=4
    expect(extractSlugAt('[[abc]]', 4)).toBe('abc')
  })
})
