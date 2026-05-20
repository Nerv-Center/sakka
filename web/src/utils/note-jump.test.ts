import { describe, it, expect } from 'vitest'
import { resolveJump } from './note-jump'

function makeMap(entries: Array<[string, string]>): Map<string, { category_slug: string }> {
  return new Map(entries.map(([slug, cat]) => [slug, { category_slug: cat }]))
}

describe('resolveJump', () => {
  it('returns the correct router path when slug is in the map', () => {
    const map = makeMap([['hello-world', 'general']])
    expect(resolveJump('my-space', 'hello-world', map)).toBe('/write/my-space/general/hello-world')
  })

  it('returns null when the slug is not in the map', () => {
    const map = makeMap([['existing-note', 'general']])
    expect(resolveJump('my-space', 'missing-slug', map)).toBeNull()
  })

  it('URI-encodes space, category, and slug with special characters', () => {
    const map = makeMap([['my note', 'my cat']])
    expect(resolveJump('my space', 'my note', map)).toBe('/write/my%20space/my%20cat/my%20note')
  })

  it('uses the category from the map, not an assumption', () => {
    const map = makeMap([
      ['note-alpha', 'cat-a'],
      ['note-beta', 'cat-b'],
    ])
    expect(resolveJump('sp', 'note-alpha', map)).toBe('/write/sp/cat-a/note-alpha')
    expect(resolveJump('sp', 'note-beta', map)).toBe('/write/sp/cat-b/note-beta')
  })
})
