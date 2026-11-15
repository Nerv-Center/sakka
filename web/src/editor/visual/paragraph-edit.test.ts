import { describe, expect, it } from 'vitest'
import { paragraphEdit } from './paragraph-edit'
import type { EditableNode, VisualIntent } from './types'

const bytes = (value: string) => new TextEncoder().encode(value).length
/** Splits a one-run plain paragraph holding all of `body` at display offset `at`. */
function split(body: string, at: number) {
  const node: EditableNode = { kind: 'editable', range: { from: 0, to: bytes(body) }, text: body }
  const intent: VisualIntent = { kind: 'paragraph', nodeRange: node.range, selection: { runRange: node.range, anchor: at, head: at, affinity: 'after' } }
  return paragraphEdit(node, intent, body)
}

describe('paragraphEdit', () => {
  it('refuses a split that would start a heading, list, enum or term', () => {
    for (const [body, at] of [['A - B', 2], ['A - B', 1], ['Text = x', 5], ['a + b', 2], ['a 1. b', 2], ['a / b: c', 2],
      ['a == b', 2], ['a 12. b', 2], ['a -', 2], ['a\t-\tb', 2]] as const)
      expect(split(body, at), `${body} at ${at}`).toBeUndefined()
  })
  it('still splits before text that starts no marker', () => {
    for (const [body, at] of [['A -- B', 2], ['A -x', 2], ['a 1 b', 2], ['a 1.b', 2], ['AB', 1]] as const)
      expect(split(body, at)?.edit, `${body} at ${at}`).toEqual({ range: { from: at, to: at }, expected: '', insert: '\n\n' })
  })
})
