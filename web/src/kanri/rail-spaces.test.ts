import { describe, it, expect } from 'vitest'
import { railSpaces } from './rail-spaces'

const SIX = ['F', 'D', 'A', 'E', 'B', 'C'].map(n => ({ slug: n.toLowerCase(), name: n }))

describe('railSpaces', () => {
  it('shows the first four by name', () => {
    expect(railSpaces(SIX, null, 4)).toEqual(['a', 'b', 'c', 'd'])
  })

  it('puts a current space outside the first four in the fourth slot', () => {
    expect(railSpaces(SIX, 'f', 4)).toEqual(['a', 'b', 'c', 'f'])
  })

  it('keeps a current space that is already shown in place', () => {
    expect(railSpaces(SIX, 'b', 4)).toEqual(['a', 'b', 'c', 'd'])
  })

  it('does not reorder when the current space switches between shown tiles', () => {
    expect(railSpaces(SIX, 'b', 4)).toEqual(railSpaces(SIX, 'c', 4))
  })

  it('ignores a current slug that is not an available space', () => {
    expect(railSpaces(SIX, 'missing', 4)).toEqual(['a', 'b', 'c', 'd'])
  })

  it('returns nothing for size 0 and honours smaller sizes', () => {
    expect(railSpaces(SIX, 'f', 0)).toEqual([])
    expect(railSpaces(SIX, 'f', 2)).toEqual(['a', 'f'])
  })

  it('breaks name ties by slug and compares in the given language', () => {
    const list = [{ slug: 'z', name: 'Same' }, { slug: 'y', name: 'Same' }, { slug: 'o', name: 'Zebra' }, { slug: 'a', name: 'Ärger' }]
    expect(railSpaces(list, null, 4, 'en')).toEqual(['a', 'y', 'z', 'o'])
  })
})
