import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { encodeLiteral, lineStartAt, type LiteralContext } from './projection'
import type { EditableNode } from './types'

// The parser-checked cases from the Rust crate: each raw spelling round-trips to its display text.
const batteryPath = resolve(dirname(fileURLToPath(import.meta.url)), '../../../../engine/crates/sakka-editor-syntax/tests/data/literal-escapes.json')
const battery = JSON.parse(readFileSync(batteryPath, 'utf8')) as { name: string; text: string; context: LiteralContext; raw: string }[]

describe('literal escapes', () => {
  it.each(battery)('encodes $name as the parser expects', c => expect(encodeLiteral(c.text, c.context, false)?.raw).toBe(c.raw))
  it('finds line starts after breaks, indentation, content blocks and heading prefixes', () => {
    const node = (from: number, to: number, contentFrom?: number): EditableNode =>
      ({ kind: 'editable', range: { from, to }, text: '', ...(contentFrom === undefined ? {} : { contentRange: { from: contentFrom, to } }) })
    expect(lineStartAt('ab\r\n \tcd', 6, node(0, 8))).toBe(true)
    expect(lineStartAt('ab\r\n \tcd', 7, node(0, 8))).toBe(false)
    expect(lineStartAt('#quote[ x]', 8, node(0, 10))).toBe(true)
    expect(lineStartAt('= x', 2, node(0, 3, 2))).toBe(true)
    expect(lineStartAt('😀 x', 5, node(0, 6))).toBe(false)
  })
})
