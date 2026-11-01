import { describe, expect, it } from 'vitest'
import { advanceLiteralProjection, inlineNodes, planVisualEdit } from './projection'
import { advanceCommandProjection } from './tiptap-projection'
import { tableFixture, tableSession } from './table-test-fixtures'
import type { DocumentTransaction, AppliedTransaction } from './document-types'
import type { LiteralRun, Projection, TableNode, VisualIntent } from './types'

describe('literal table source maps', () => {
  it('advances successive cell typing without worker replies, shifting all table metadata and preserving other cells', () => {
    const f = tableFixture([['A', 'B'], ['C', 'D']], { header: true, style: true, comment: true }), owner = tableSession(f.body)
    let projection = f.projection
    for (const value of ['#', '😀', '*']) {
      const node = projection.nodes[0] as TableNode
      if (node.table.kind !== 'literal') throw new Error('literal table expected')
      const cell = node.table.cells[0]!, run = (cell.children?.[0] ?? inlineNodes({ kind: 'editable', range: cell.contentRange, text: cell.text })[0]) as LiteralRun
      const intent: VisualIntent = { kind: 'replace', text: value, nodeRange: cell.range, selection: { runRange: run.range, anchor: run.text.length, head: run.text.length, affinity: 'after' } }
      const plan = planVisualEdit(projection, intent, owner.snapshot())
      expect(plan).not.toHaveProperty('kind', 'rejected')
      const change = owner.transact(plan as DocumentTransaction)
      expect(change.kind).toBe('applied')
      const next = advanceLiteralProjection(projection, change as AppliedTransaction)
      expect(next).not.toHaveProperty('kind', 'needsParse')
      projection = next as Projection
    }
    const node = projection.nodes[0] as TableNode
    expect(node.table).toMatchObject({ columns: 2, cells: [{ text: 'A#😀*' }, { text: 'B' }, { text: 'C' }, { text: 'D' }] })
    expect(node.structuralRevision).toBe(0)
    expect(owner.snapshot().document.body).toBe(f.body.replace('[A]', '[A\\#😀\\*]'))
    expect(node.range.to).toBe(f.node.range.to + 8)
    if (node.table.kind !== 'literal') throw new Error('literal table expected')
    expect(node.table.header!.range.to).toBe(f.table.header!.range.to + 8)
    expect(node.table.presentation).toEqual(f.table.presentation)
    expect(node.table.cells[1]!.range.from).toBe(f.table.cells[1]!.range.from + 8)
  })
  it('advances a forced break inside a cell, and rejects creating paragraphs or headings inside cells', () => {
    const f = tableFixture([['AB']]), owner = tableSession(f.body), cell = f.table.cells[0]!
    const base = { nodeRange: cell.range, selection: { runRange: cell.contentRange, anchor: 1, head: 1, affinity: 'after' as const } }
    for (const intent of [{ ...base, kind: 'paragraph' }, { ...base, kind: 'heading', level: 1 }] as VisualIntent[]) {
      expect(planVisualEdit(f.projection, intent, owner.snapshot())).toMatchObject({ code: 'unsupported_edit' })
    }
    const intent: VisualIntent = { ...base, kind: 'break' }, plan = planVisualEdit(f.projection, intent, owner.snapshot())
    expect(plan).not.toHaveProperty('kind', 'rejected')
    const next = advanceCommandProjection(f.projection, intent, (plan as DocumentTransaction).edits, 1)
    expect(next?.nodes[0]).toMatchObject({ table: { cells: [{ text: 'A\nB', children: [{ text: 'A' }, { kind: 'break' }, { text: 'B' }] }] } })
  })
  it('preserves tables after an earlier paragraph split changes the number of projected blocks', () => {
    const f = tableFixture([['A']], { prefix: 'one two\n\n' }), owner = tableSession(f.body)
    f.projection.nodes.unshift({ kind: 'editable', range: { from: 0, to: 7 }, text: 'one two' }, { kind: 'opaque', range: { from: 7, to: 9 }, reason: 'paragraph_separator' })
    const intent: VisualIntent = { kind: 'paragraph', nodeRange: { from: 0, to: 7 }, selection: { runRange: { from: 0, to: 7 }, anchor: 3, head: 3, affinity: 'after' } }
    const plan = planVisualEdit(f.projection, intent, owner.snapshot()) as DocumentTransaction
    const next = advanceCommandProjection(f.projection, intent, plan.edits, 1)
    expect(next?.nodes).toHaveLength(5)
    expect(next?.nodes[0]).toMatchObject({ text: 'one' })
    expect(next?.nodes[2]).toMatchObject({ text: ' two' })
    expect(next?.nodes[4]).toMatchObject({ role: 'table', table: { cells: [{ text: 'A' }] } })
  })

})
