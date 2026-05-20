import { describe, it, expect } from 'vitest'
import { noteRoute } from './note-paths'

describe('noteRoute', () => {
  it('produces the correct path for simple slugs', () => {
    expect(noteRoute('my-space', 'general', 'hello-world')).toBe('/write/my-space/general/hello-world')
  })

  it('URI-encodes spaces in all three segments', () => {
    expect(noteRoute('my space', 'my cat', 'my note')).toBe('/write/my%20space/my%20cat/my%20note')
  })

  it('URI-encodes special characters', () => {
    expect(noteRoute('space/one', 'cat&two', 'slug=three')).toBe(
      '/write/space%2Fone/cat%26two/slug%3Dthree'
    )
  })

  it('handles unicode characters', () => {
    const result = noteRoute('sp', 'cat', 'こんにちは')
    expect(result).toBe('/write/sp/cat/%E3%81%93%E3%82%93%E3%81%AB%E3%81%A1%E3%81%AF')
  })
})
