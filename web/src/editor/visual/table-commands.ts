import { authorTable, tableInsertionPadding } from './table-authoring'
import type { ParsedTable } from './clipboard'
import { TABLE_LIMITS } from './clipboard'
import { encodeTableInput } from './table-content'
import { createCoordinates } from './source-coordinates'
import type { DocumentTransaction, EditRejected, RawSelection, SourceSnapshot } from './document-types'
import type { ByteRange, ImportProvenance, RawEdit, TableCell, TableCommand, TableSelection } from './types'

const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true })
const size = (text: string) => encoder.encode(text).length
const point = (at: number): ByteRange => ({ from: at, to: at })
const caret = (at: number) => ({ anchor: at, head: at, affinity: 'after' as const })
const reject = (snapshot: SourceSnapshot, code: EditRejected['code'] = 'unsupported_edit'): EditRejected => ({ kind: 'rejected', code, revision: snapshot.revision })

/** Plan source argument edits from CST ranges, never serialize an editor table. */
export function planTablePaste(target: TableSelection, input: ParsedTable, snapshot: SourceSnapshot): DocumentTransaction | EditRejected {
  const checked = validateTarget(target, snapshot, 'tablePaste')
  if (checked) return checked
  const table = target.node.table
  if (table.kind !== 'literal') return reject(snapshot)
  const data = encodeTableInput(input)
  if ('code' in data) return reject(snapshot, data.code)
  const oldRows = table.cells.length / table.columns
  const rows = Math.max(oldRows, target.row + data.rows.length), columns = Math.max(table.columns, target.column + data.rows[0]!.length)
  if (!dimensions(rows, columns)) return reject(snapshot, 'limit')
  const edit = editor(snapshot), edits: RawEdit[] = []
  const valueAt = (row: number, column: number) => data.rows[row-target.row]?.[column-target.column]?.raw
  if (columns !== table.columns) edits.push(edit(table.columnsRange, String(columns)))
  for (let row = 0; row < oldRows; row++) {
    for (let column = 0; column < table.columns; column++) {
      const value = valueAt(row, column), cell = table.cells[row * table.columns + column]!
      if (value === undefined) continue
      if (cell.trivia?.length) return reject(snapshot)
      edits.push(edit(cell.contentRange, value))
    }
    if (columns > table.columns) {
      const last = table.cells[(row + 1) * table.columns - 1]!
      const values = Array.from({ length: columns - table.columns }, (_, index) => `[${valueAt(row, table.columns + index) ?? ''}]`)
      edits.push(edit(point(last.range.to), ', ' + values.join(', ')))
    }
  }
  if (rows > oldRows) {
    const appended = Array.from({ length: rows - oldRows }, (_, index) => Array.from({ length: columns }, (_, column) => `[${valueAt(oldRows + index, column) ?? ''}]`).join(', '))
    edits.push(appendArguments(table, appended.join(',' + separator(snapshot, table.argsRange.to) + '  '), edit, separator(snapshot, table.argsRange.to)))
  }
  return transaction(snapshot, target, edits, 'paste')
}

/** Row, column and presentation changes use only parser-proved delimiters. */
export function planTableCommand(target: TableSelection, command: TableCommand, snapshot: SourceSnapshot): DocumentTransaction | EditRejected {
  const capability = ({ row: 'tableRow', column: 'tableColumn', header: 'tableHeader', style: 'tableStyle', delete: 'tableDelete' } as const)[command.kind]
  const checked = validateTarget(target, snapshot, capability)
  if (checked) return checked
  const table = target.node.table, edit = editor(snapshot), edits: RawEdit[] = []
  if (command.kind === 'style') {
    const values = { stroke: command.preset === 'simple' ? 'none' : '0.5pt + luma(78%)', fill: command.preset === 'striped' ? '(x, y) => if calc.odd(y) { luma(96%) }' : 'none' }
    const added: string[] = []
    for (const name of ['stroke', 'fill'] as const) {
      const existing = table.presentation.find(value => value.name === name)
      if (existing) {
        if (table.trivia.some(comment => overlaps(comment, existing.valueRange))) return reject(snapshot)
        edits.push(edit(existing.valueRange, values[name]))
      }
      else added.push(`${name}: ${values[name]}`)
    }
    if (added.length) edits.push(appendArguments(table, added.join(', '), edit, separator(snapshot, table.argsRange.to)))
    return transaction(snapshot, target, edits, 'visual')
  }
  if (table.kind !== 'literal') return reject(snapshot)
  const rows = table.cells.length / table.columns
  if (command.kind === 'delete') return transaction(snapshot, target, [edit(target.node.range, '')], 'visual')
  if (command.kind === 'header') {
    if (command.enabled === !!table.header) return reject(snapshot)
    const first = table.cells[0]!, last = table.cells[table.columns-1]!
    if (command.enabled) {
      const wrapped = { from: first.range.from, to: last.range.to }
      if (overlaps(table.columnsRange, wrapped) || table.presentation.some(argument => overlaps(argument.range, wrapped))) return reject(snapshot)
      edits.push(edit(point(first.range.from), 'table.header('), edit(point(last.range.to), ')'))
    } else {
      const header = table.header!
      const prefix = { from: header.range.from, to: header.argsRange.from }, suffix = { from: header.argsRange.to, to: header.range.to }
      if (table.trivia.some(comment => overlaps(comment, prefix) || overlaps(comment, suffix))) return reject(snapshot)
      edits.push(edit(prefix, ''), edit(suffix, ''))
      if (last.comma && header.comma) edits.push(edit(header.comma, ''))
    }
  } else {
    const count = command.kind === 'row' ? rows : table.columns, index = command.index
    if (!Number.isInteger(index) || index < 0 || index >= count + (command.action === 'insert' ? 1 : 0) || command.action === 'remove' && count <= 1) return reject(snapshot)
    if (command.action === 'insert' && !dimensions(rows + (command.kind === 'row' ? 1 : 0), table.columns + (command.kind === 'column' ? 1 : 0))) return reject(snapshot, 'limit')
    if (command.kind === 'row') {
      if (command.action === 'insert') {
        const content = Array.from({ length: table.columns }, () => '[]').join(', ')
        if (index === rows) edits.push(appendArguments(table, content, edit, separator(snapshot, table.argsRange.to)))
        else if (index === 0 && table.header) return reject(snapshot)
        else edits.push(edit(point(table.cells[index * table.columns]!.range.from), content + ', '))
      } else if (index === 0 && table.header) {
        const header = table.header
        if (table.trivia.some(comment => overlaps(comment, header.range))) return reject(snapshot)
        edits.push(edit(header.range, '')); if (header.comma) edits.push(edit(header.comma, ''))
      } else for (const cell of table.cells.slice(index * table.columns, (index + 1) * table.columns)) removeCell(cell, edits, edit)
    } else {
      edits.push(edit(table.columnsRange, String(table.columns + (command.action === 'insert' ? 1 : -1))))
      for (let row = 0; row < rows; row++) {
        if (command.action === 'remove') removeCell(table.cells[row * table.columns + index]!, edits, edit)
        else if (index === table.columns) edits.push(edit(point(table.cells[(row+1) * table.columns-1]!.range.to), ', []'))
        else edits.push(edit(point(table.cells[row * table.columns + index]!.range.from), '[], '))
      }
    }
  }
  return transaction(snapshot, target, edits, 'visual')
}

/** A one-time import authors only literal source; provenance creates no live binding. */
export function planImportTable(input: ParsedTable, provenance: ImportProvenance | undefined, snapshot: SourceSnapshot, selection?: RawSelection): DocumentTransaction | EditRejected {
  const data = encodeTableInput(input)
  if ('code' in data) return reject(snapshot, data.code)
  const end = size(snapshot.document.body), at = selection?.head ?? end, padding = tableInsertionPadding(snapshot.document.body, at)
  if (!padding || selection && selection.anchor !== selection.head) return reject(snapshot, 'invalid_boundary')
  const { eol, prefix, suffix } = padding
  if (provenance && (typeof provenance.label !== 'string' || provenance.label.length > 256 || typeof provenance.importedAt !== 'string' || provenance.importedAt.length > 64 || provenance.sourceId !== undefined && (typeof provenance.sourceId !== 'string' || provenance.sourceId.length > 128))) return reject(snapshot)
  const authored = authorTable(data, eol, at + size(prefix), provenance)
  const insert = prefix + authored.raw + suffix
  if (end + size(insert) > 4 * 1024 * 1024) return reject(snapshot, 'limit')
  return { baseRevision: snapshot.revision, origin: 'paste', edits: [{ range: point(at), expected: '', insert }], selection: selection ?? caret(at), selectionAfter: caret(authored.node.table.kind === 'literal' ? authored.node.table.cells[0]!.contentRange.from : end), historyGroup: `table:import:${snapshot.revision}` }
}

function validateTarget(target: TableSelection, snapshot: SourceSnapshot, capability: string): EditRejected | undefined {
  if (target.revision !== snapshot.revision || target.node.structuralRevision !== undefined && target.node.structuralRevision !== snapshot.revision) return reject(snapshot, 'stale_revision')
  if (target.node.kind !== 'editable' || target.node.role !== 'table' || !target.node.table || !target.node.capabilities?.includes(capability as never)) return reject(snapshot)
  const table = target.node.table
  if (!Number.isInteger(target.row) || !Number.isInteger(target.column) || target.row < 0 || target.column < 0 || target.column >= table.columns || table.kind === 'literal' && target.row >= table.cells.length / table.columns) return reject(snapshot)
  const bytes = encoder.encode(snapshot.document.body)
  const valid = (range: ByteRange) => Number.isSafeInteger(range.from) && Number.isSafeInteger(range.to) && range.from >= target.node.range.from && range.to >= range.from && range.to <= target.node.range.to && range.to <= bytes.length && (range.from === bytes.length || (bytes[range.from]! & 0xc0) !== 0x80) && (range.to === bytes.length || (bytes[range.to]! & 0xc0) !== 0x80)
  if (!valid(target.node.range) || !valid(table.columnsRange) || !valid(table.argsRange) || !dimensions(table.kind === 'literal' ? table.cells.length / table.columns : 1, table.columns)) return reject(snapshot, 'invalid_boundary')
  const integer = decoder.decode(bytes.subarray(table.columnsRange.from, table.columnsRange.to)).replaceAll('_', '')
  if (Number(integer) !== table.columns) return reject(snapshot, 'source_mismatch')
  if (table.kind === 'literal' && table.cells.some(cell => !valid(cell.range) || !valid(cell.contentRange) || cell.contentRange.from !== cell.range.from+1 || cell.contentRange.to !== cell.range.to-1 || bytes[cell.range.from] !== 91 || bytes[cell.range.to-1] !== 93)) return reject(snapshot, 'source_mismatch')
  return undefined
}
function editor(snapshot: SourceSnapshot) {
  const bytes = encoder.encode(snapshot.document.body)
  return (range: ByteRange, insert: string): RawEdit => ({ range, expected: decoder.decode(bytes.subarray(range.from, range.to)), insert })
}
function appendArguments(table: { argsRange: ByteRange; trailingComma: boolean }, content: string, edit: ReturnType<typeof editor>, eol: string): RawEdit {
  return edit(point(table.argsRange.to), (table.trailingComma ? '' : ',') + eol + '  ' + content + ',' + eol)
}
function removeCell(cell: TableCell, edits: RawEdit[], edit: ReturnType<typeof editor>) {
  edits.push(edit(cell.range, '')); if (cell.comma) edits.push(edit(cell.comma, ''))
}
function transaction(snapshot: SourceSnapshot, target: TableSelection, edits: RawEdit[], origin: 'paste' | 'visual'): DocumentTransaction | EditRejected {
  edits = edits.filter(edit => edit.insert !== edit.expected).sort((a, b) => a.range.from - b.range.from || a.range.to - b.range.to)
  const merged: RawEdit[] = []
  for (const edit of edits) {
    const last = merged.at(-1)
    if (last && last.range.from === last.range.to && edit.range.from === edit.range.to && last.range.to === edit.range.from) last.insert += edit.insert
    else { if (last && last.range.to > edit.range.from) return reject(snapshot); merged.push(edit) }
  }
  if (!merged.length) return reject(snapshot)
  if (size(snapshot.document.body) + merged.reduce((delta, edit) => delta + size(edit.insert) - edit.range.to + edit.range.from, 0) > 4 * 1024 * 1024) return reject(snapshot, 'limit')
  const table = target.node.table, at = table.kind === 'literal' ? table.cells[target.row * table.columns + target.column]!.contentRange.from : target.node.range.from
  return { baseRevision: snapshot.revision, origin, edits: merged, selection: caret(at), historyGroup: `table:${origin}:${snapshot.revision}` }
}
function dimensions(rows: number, columns: number): boolean {
  return Number.isInteger(rows) && Number.isInteger(columns) && rows >= 1 && columns >= 1 && rows <= TABLE_LIMITS.maxRows && columns <= TABLE_LIMITS.maxColumns && rows * columns <= TABLE_LIMITS.maxCells
}
function overlaps(a: ByteRange, b: ByteRange) { return a.from < b.to && a.to > b.from }

function separator(snapshot: SourceSnapshot, at: number): string {
  const value = createCoordinates(snapshot.document.body).paragraphSeparator(at)
  return typeof value === 'string' ? value : '\n'
}
