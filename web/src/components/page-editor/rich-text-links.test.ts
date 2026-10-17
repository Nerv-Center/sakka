import { expect, it } from 'vitest'
import { validateTextLinks, retainTextLinks } from './rich-text-links'
const target = { target: { kind: 'portal' as const, scope: { kind: 'this_space' as const } } }
it('preserves known pasted markers and rejects missing or forged map entries', () => {
  expect(validateTextLinks('<a href="#sakka-link-cast">Cast</a>', { cast: target })).toBe(true)
  expect(validateTextLinks('<a href="#sakka-link-missing">Copied</a>', { cast: target })).toBe(false)
  expect(validateTextLinks('<a href="#sakka-link-constructor">Bad</a>', {})).toBe(false)
  expect(validateTextLinks('<a href="#sakka-link-%63ast">Encoded</a>', { cast: target })).toBe(false)
})
it('retains links still used by other slide bodies and drops removed references', () => {
  const links = { cast: target, trailer: target, removed: target }
  expect(retainTextLinks(['<a href="#sakka-link-cast">Cast</a>', '<a href="#sakka-link-trailer">Trailer</a>'], links)).toEqual({ cast: target, trailer: target })
})
