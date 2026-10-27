import { expect, it } from 'vitest'
import { prepareTableImport } from './table-import'
import { tableSession, byteLength } from './table-test-fixtures'
import { isProjection } from './projection-validation'
import type { ParsedTable } from './clipboard'
import type { Projection } from './types'
const input: ParsedTable = { header: false, rows: [[[{ kind: 'text', text: 'Cell' }]]] }
const withoutLocalFreshness = (projection: Projection) => JSON.parse(JSON.stringify(projection, (key, value) => key === 'structuralRevision' ? undefined : value))
const caret = (at: number) => ({ anchor: at, head: at, affinity: 'after' as const })
it('uses the point proof before a later shadow and refuses the same import after that shadow', () => {
  const body = 'Before\n\n#let table = x => x\n\nAfter', owner = tableSession(body), end = body.indexOf('#'), after = body.lastIndexOf('After')
  const projection: Projection = { revision: 0, mode: 'visual', byteLength: byteLength(body), tableInsertionEnd: end, diagnostics: [], nodes: [
    { kind: 'editable', range: { from: 0, to: 6 }, text: 'Before' },
    { kind: 'opaque', range: { from: 6, to: after }, reason: 'unsupported_syntax' },
    { kind: 'editable', range: { from: after, to: body.length }, text: 'After' },
  ] }
  expect(prepareTableImport(projection, input, undefined, owner.snapshot(), caret(after+2))).toMatchObject({ code: 'unsupported_edit' })
  const before = prepareTableImport(projection, input, undefined, owner.snapshot(), caret(3))
  if ('kind' in before) throw new Error(before.code)
  expect(before.transaction.edits).toHaveLength(1); expect(before.transaction.edits[0]!.range).toEqual({ from: 3, to: 3 })
  expect(isProjection(withoutLocalFreshness(before.projection))).toBe(true)
  owner.transact(before.transaction)
  expect(owner.snapshot().document.body).toBe(body.slice(0, 3) + before.transaction.edits[0]!.insert + body.slice(3))
  expect(before.projection.tableInsertionEnd).toBe(end + byteLength(before.transaction.edits[0]!.insert))
})
it('refuses a marked, noncollapsed, or stale paragraph selection instead of moving to EOF', () => {
  const body = '*bold*', owner = tableSession(body)
  const projection: Projection = { revision: 0, mode: 'visual', tableInsertionEnd: body.length, byteLength: body.length, diagnostics: [], nodes: [{ kind: 'editable', range: { from: 0, to: 6 }, text: 'bold', children: [
    { kind: 'text', range: { from: 1, to: 5 }, text: 'bold', maps: [{ kind: 'identity', range: { from: 1, to: 5 }, display: { from: 0, to: 4 } }], marks: [{ kind: 'strong', range: { from: 0, to: 6 }, contentRange: { from: 1, to: 5 } }] },
  ] }] }
  expect(prepareTableImport(projection, input, undefined, owner.snapshot(), caret(2))).toMatchObject({ code: 'unsupported_edit' })
  expect(prepareTableImport(projection, input, undefined, owner.snapshot(), { anchor: 1, head: 3, affinity: 'after' })).toMatchObject({ code: 'unsupported_edit' })
  expect(prepareTableImport({ ...projection, revision: 1 }, input, undefined, owner.snapshot(), caret(2))).toMatchObject({ code: 'stale_revision' })
  expect(owner.snapshot().document.body).toBe(body)
})
it('uses existing paragraph separators at a block boundary without inserting extra blank lines', () => {
  const body = 'One\r\n\r\nTwo', owner = tableSession(body)
  const projection: Projection = { revision: 0, mode: 'visual', tableInsertionEnd: body.length, byteLength: body.length, diagnostics: [], nodes: [
    { kind: 'editable', range: { from: 0, to: 3 }, text: 'One' }, { kind: 'opaque', range: { from: 3, to: 7 }, reason: 'paragraph_separator' }, { kind: 'editable', range: { from: 7, to: 10 }, text: 'Two' },
  ] }
  const result = prepareTableImport(projection, input, undefined, owner.snapshot(), caret(7))
  if ('kind' in result) throw new Error(result.code)
  const insert = result.transaction.edits[0]!.insert
  expect(insert.startsWith('#table(')).toBe(true); expect(insert.endsWith(')\r\n\r\n')).toBe(true)
  expect(isProjection(withoutLocalFreshness(result.projection))).toBe(true)
  owner.transact(result.transaction)
  expect(owner.snapshot().document.body).toBe('One\r\n\r\n' + insert + 'Two')
})