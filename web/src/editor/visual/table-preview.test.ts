import { prepareTableImport } from './table-import'
import { describe, expect, it } from 'vitest'
import { prepareTableEdit } from './table-preview'
import { parseClipboardTable, TABLE_LIMITS, type ParsedTable } from './clipboard'
import { planVisualEdit, advanceLiteralProjection } from './projection'
import { tableFixture, tableSession } from './table-test-fixtures'
import type { AppliedTransaction, DocumentTransaction } from './document-types'
import type { Projection, TableNode } from './types'
const parse = (text: string) => parseClipboardTable({ text }, TABLE_LIMITS) as ParsedTable

describe('table presentation after a source operation', () => {
  it('pastes a rectangle then immediately types in the new last cell without parsing', () => {
    const f = tableFixture([['A', 'B'], ['C', 'D']], { header: true, style: true }), owner = tableSession(f.body)
    const prepared = prepareTableEdit(f.projection, f.selection(1, 1), { kind: 'paste', input: parse('one\ttwo\tthree\tfour\nfive\tsix\tseven\teight') }, owner.snapshot())
    expect(prepared).not.toHaveProperty('kind', 'rejected')
    if ('kind' in prepared) throw new Error(prepared.code)
    expect(owner.transact(prepared.transaction).kind).toBe('applied')
    const node = prepared.projection.nodes[0] as TableNode
    expect(node.table).toMatchObject({ columns: 5, cells: [{ text: 'A' }, { text: 'B' }, { text: '' }, { text: '' }, { text: '' }, { text: 'C' }, { text: 'one' }, { text: 'two' }, { text: 'three' }, { text: 'four' }, { text: '' }, { text: 'five' }, { text: 'six' }, { text: 'seven' }, { text: 'eight' }] })
    if (node.table.kind !== 'literal') throw new Error('literal table expected')
    const cell = node.table.cells.at(-1)!, run = cell.children?.[0]
    expect(run?.kind).toBe('text')
    if (run?.kind !== 'text') throw new Error('literal run expected')
    const planned = planVisualEdit(prepared.projection, { kind: 'replace', text: '#', nodeRange: cell.range, selection: { runRange: run.range, anchor: 5, head: 5, affinity: 'after' } }, owner.snapshot())
    expect(planned).not.toHaveProperty('kind', 'rejected')
    const change = owner.transact(planned as DocumentTransaction) as AppliedTransaction
    const next = advanceLiteralProjection(prepared.projection, change) as Projection
    expect(owner.snapshot().document.body).toContain('[eight\\#]')
    expect(next.nodes[0]).toMatchObject({ table: { cells: expect.arrayContaining([expect.objectContaining({ text: 'eight#' })]) } })
    expect(owner.undo()?.document.body).toBe(change.document.body.replace('eight\\#', 'eight'))
    expect(owner.undo()?.document.body).toBe(f.body)
  })
  it('keeps new row/column/header and style coordinates exact before a fresh parser response', () => {
    for (const command of [{ kind: 'row', action: 'insert', index: 2 }, { kind: 'column', action: 'insert', index: 1 }, { kind: 'column', action: 'remove', index: 1 }, { kind: 'row', action: 'remove', index: 0 }, { kind: 'header', enabled: false }, { kind: 'style', preset: 'striped' }] as const) {
      const f = tableFixture([['A', 'B'], ['C', 'D']], { header: true, style: true }), owner = tableSession(f.body)
      const prepared = prepareTableEdit(f.projection, f.selection(), { kind: 'command', command }, owner.snapshot())
      expect(prepared).not.toHaveProperty('kind', 'rejected')
      if ('kind' in prepared) throw new Error(prepared.code)
      expect(owner.transact(prepared.transaction).kind).toBe('applied')
      const node = prepared.projection.nodes[0] as TableNode
      if (node.table.kind !== 'literal') throw new Error('literal table expected')
      const raw = new TextEncoder().encode(owner.snapshot().document.body), decode = (from: number, to: number) => new TextDecoder().decode(raw.subarray(from, to))
      expect(decode(node.table.columnsRange.from, node.table.columnsRange.to)).toBe(String(node.table.columns))
      for (const cell of node.table.cells) {
        expect(decode(cell.range.from, cell.range.to)).toBe(`[${cell.text}]`)
        expect(decode(cell.contentRange.from, cell.contentRange.to)).toBe(cell.text)
      }
      if (node.table.header) expect(decode(node.table.header.range.from, node.table.header.range.to)).toMatch(/^table\.header\(/)
      for (const value of node.table.presentation) expect(decode(value.range.from, value.range.to)).toContain(value.name + ':')
      expect(node.structuralRevision).toBe(0)
      expect(owner.undo()?.document.body).toBe(f.body)
    }
  })
  it('does not claim a newly authored table is visual without a current builtin proof', () => {
    const body = '#let table = x => x', owner = tableSession(body)
    const projection: Projection = { revision: 0, mode: 'visual', byteLength: new TextEncoder().encode(body).length, nodes: [{ kind: 'opaque', range: { from: 0, to: body.length }, reason: 'unsupported_syntax' }], diagnostics: [] }
    expect(prepareTableImport(projection, parse('A'), undefined, owner.snapshot(), { anchor: body.length, head: body.length, affinity: 'after' })).toMatchObject({ code: 'unsupported_edit' })
    expect(owner.snapshot().document.body).toBe(body)
  })

})
