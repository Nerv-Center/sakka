import { describe, expect, it } from 'vitest'
import { encodeInline } from './table-content'

describe('inline encoding', () => {
  it('writes no delimiter inside a word between runs', () => {
    const result = encodeInline([{ kind: 'strong', children: [{ kind: 'text', text: 'a' }] }, { kind: 'text', text: 'b' }], { before: '', after: '', lineStart: true }, [])
    expect(result).toMatchObject({ raw: 'ab', text: 'ab' })
    if ('code' in result) return
    expect(result.children).toEqual([{ kind: 'text', text: 'ab', range: { from: 0, to: 2 }, marks: [], maps: [{ kind: 'identity', range: { from: 0, to: 2 }, display: { from: 0, to: 2 } }] }])
  })
})
