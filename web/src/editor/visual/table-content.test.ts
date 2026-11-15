import { describe, expect, it, vi } from 'vitest'
import { encodeInline } from './table-content'
import type { InlineRun } from './clipboard'

/** `count` bold words, each between about 40 characters of plain text. */
function boldSpans(count: number): InlineRun[] {
  return Array.from({ length: count }, (): InlineRun[] => [{ kind: 'text', text: ' some plain words around the next one ' }, { kind: 'strong', children: [{ kind: 'text', text: 'bold' }] }]).flat()
}

describe('inline encoding', () => {
  it('writes no delimiter inside a word between runs', () => {
    const result = encodeInline([{ kind: 'strong', children: [{ kind: 'text', text: 'a' }] }, { kind: 'text', text: 'b' }], { before: '', after: '', lineStart: true }, [])
    expect(result).toMatchObject({ raw: 'ab', text: 'ab' })
    if ('code' in result) return
    expect(result.children).toEqual([{ kind: 'text', text: 'ab', range: { from: 0, to: 2 }, marks: [], maps: [{ kind: 'identity', range: { from: 0, to: 2 }, display: { from: 0, to: 2 } }] }])
  })

  it('encodes many bold spans in linear work', () => {
    const encode = TextEncoder.prototype.encode
    let encoded = 0
    const spy = vi.spyOn(TextEncoder.prototype, 'encode').mockImplementation(function (this: TextEncoder, input?: string) {
      encoded += input?.length ?? 0
      return encode.call(this, input)
    })
    try {
      const result = encodeInline(boldSpans(2000), { before: '', after: '', lineStart: true }, [], { charge() {}, maxBytes: 1 << 20 })
      if ('code' in result) throw new Error(`rejected ${result.code}`)
      expect(result.raw.length).toBeGreaterThan(80_000)
      expect(encoded).toBeLessThan(8 * result.raw.length)
    } finally {
      spy.mockRestore()
    }
  })
})
