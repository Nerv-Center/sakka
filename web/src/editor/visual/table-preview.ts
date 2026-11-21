import type { ParsedTable } from './clipboard'
import { encodeTableInput, type EncodedCell } from './table-content'
import { planTableCommand, planTablePaste } from './table-commands'
import { editMapper, isTable, mapTableNode, offsetInline } from './table-projection'
import { moveMedia, moveProjectionOffsets } from './projection-offsets'
import { createCoordinates } from './source-coordinates'
import type { DocumentTransaction, EditRejected, SourceSnapshot } from './document-types'
import type { Projection, ProjectionNode, RawEdit, TableCell, TableCommand, TableNode, TableSelection, TableStyleValue } from './types'

export type TableOperation = { kind: 'paste'; input: ParsedTable } | { kind: 'command'; command: TableCommand }
export type TableEditPreview = { transaction: DocumentTransaction; projection: Projection }
const size = (value: string) => new TextEncoder().encode(value).length
const empty: EncodedCell = { raw: '', text: '', children: [{ kind: 'text', text: '', range: { from: 0, to: 0 }, marks: [], maps: [{ kind: 'identity', range: { from: 0, to: 0 }, display: { from: 0, to: 0 } }] }] }

/** Build a disposable presentation only from guarded edits and their known literal inputs. */
export function prepareTableEdit(projection: Projection, target: TableSelection, operation: TableOperation, snapshot: SourceSnapshot): TableEditPreview | EditRejected {
  const reject = (): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code: 'unsupported_edit' })
  if (projection.revision !== snapshot.revision || !projection.nodes.includes(target.node)) return reject()
  const transaction = operation.kind === 'paste' ? planTablePaste(target, operation.input, snapshot) : planTableCommand(target, operation.command, snapshot)
  if ('kind' in transaction) return transaction
  const edits = transaction.edits, map = editMapper(edits), original = target.node.table
  let next: TableNode | undefined = mapTableNode(target.node, map)
  next.structuralRevision = projection.revision
  next.table.columnsRange = map.range(original.columnsRange, true)
  const table = next.table
  const insertions = new Map(edits.filter(edit => edit.range.from === edit.range.to).map(edit => [edit.range.from, edit]))
  const at = (position: number) => insertions.get(position)
  const eol = createCoordinates(snapshot.document.body).paragraphSeparator(original.argsRange.to)
  if (typeof eol !== 'string') return reject()
  const prefix = (original.trailingComma ? '' : ',') + eol + '  '
  const append = (rows: EncodedCell[][]): TableCell[] | undefined => {
    const edit = at(original.argsRange.to)
    if (!edit) return undefined
    table.trailingComma = true
    return authoredCells(edit, prefix, rows, ',' + eol, eol, map)
  }
  if (operation.kind === 'paste') {
    if (original.kind !== 'literal' || table.kind !== 'literal') return reject()
    const encoded = encodeTableInput(operation.input)
    if ('code' in encoded) return reject()
    const columns = Math.max(original.columns, target.column + encoded.rows[0]!.length), oldRows = original.cells.length / original.columns
    const rows = Math.max(oldRows, target.row + encoded.rows.length), cells: TableCell[] = []
    const value = (row: number, column: number) => encoded.rows[row-target.row]?.[column-target.column]
    for (let row = 0; row < oldRows; row++) {
      for (let column = 0; column < original.columns; column++) {
        const index = row * original.columns + column, prior = original.cells[index]!, input = value(row, column)
        cells.push(input ? replaceCell(prior, input, map) : table.cells[index]!)
      }
      if (columns > original.columns) {
        const oldLast = original.cells[(row+1) * original.columns - 1]!, edit = at(oldLast.range.to)
        if (!edit) return reject()
        const values = Array.from({ length: columns-original.columns }, (_, column) => value(row, original.columns+column) ?? empty)
        const added = authoredCells(edit, ', ', [values], '', eol, map)
        if (!added) return reject()
        added.at(-1)!.comma = cells.at(-1)!.comma
        const from = map.point(edit.range.from, -1); cells.at(-1)!.comma = { from, to: from+1 }
        cells.push(...added)
      }
    }
    if (rows > oldRows) {
      const values = Array.from({ length: rows-oldRows }, (_, row) => Array.from({ length: columns }, (_, column) => value(oldRows+row, column) ?? empty))
      const added = append(values)
      if (!added) return reject()
      cells.push(...added)
    }
    table.columns = columns; table.cells = cells
  } else if (operation.command.kind === 'style') {
    const preset = operation.command.preset
    const values = { stroke: preset === 'simple' ? 'none' : '0.5pt + luma(78%)', fill: preset === 'striped' ? '(x, y) => if calc.odd(y) { luma(96%) }' : 'none' }
    const normalized: Record<'stroke' | 'fill', TableStyleValue> = { stroke: { kind: preset === 'simple' ? 'none' : 'gridStroke' }, fill: { kind: preset === 'striped' ? 'striped' : 'none' } }
    const added = (['stroke', 'fill'] as const).filter(name => !original.presentation.some(value => value.name === name))
    table.presentation = table.presentation.map((value, index) => {
      if (value.name !== 'stroke' && value.name !== 'fill') return value
      const prior = original.presentation[index]!
      return { ...value, range: map.range(prior.range, true), valueRange: map.range(prior.valueRange, true), value: normalized[value.name] }
    })
    if (added.length) {
      const edit = at(original.argsRange.to)
      if (!edit || edit.insert !== prefix + added.map(name => `${name}: ${values[name]}`).join(', ') + ',' + eol) return reject()
      let offset = map.point(edit.range.from, -1) + size(prefix)
      for (const name of added) {
        const from = offset, valueFrom = from + size(name + ': '); offset = valueFrom + size(values[name])
        table.presentation.push({ name, range: { from, to: offset }, valueRange: { from: valueFrom, to: offset }, value: normalized[name], comma: { from: offset, to: offset+1 } })
        offset += 2
      }
      table.trailingComma = true
    }
  } else {
    const command = operation.command
    if (original.kind !== 'literal' || table.kind !== 'literal') return reject()
    const rows = original.cells.length / original.columns
    if (command.kind === 'delete') next = undefined
    else if (command.kind === 'header') {
      if (!command.enabled) delete table.header
      else {
        const first = original.cells[0]!, last = original.cells[original.columns-1]!
        const from = map.point(first.range.from, -1), to = map.point(last.range.to, 1)
        table.header = { range: { from, to }, argsRange: { from: from + size('table.header('), to: to-1 }, trailingComma: false, ...(last.comma ? { comma: map.range(last.comma) } : {}) }
        delete table.cells[original.columns-1]!.comma
      }
    } else if (command.kind === 'row') {
      if (command.action === 'remove') {
        table.cells.splice(command.index * table.columns, table.columns)
        if (!command.index) delete table.header
      } else {
        let added: TableCell[] | undefined
        const values = Array.from({ length: table.columns }, () => empty)
        if (command.index === rows) added = append([values])
        else {
          const edit = at(original.cells[command.index * table.columns]!.range.from)
          added = edit ? authoredCells(edit, '', [values], ', ', eol, map) : undefined
        }
        if (!added) return reject()
        table.cells.splice(command.index * table.columns, 0, ...added)
      }
    } else if (command.kind === 'column') {
      const cells: TableCell[] = []
      for (let row = 0; row < rows; row++) {
        const rowCells = table.cells.slice(row * original.columns, (row+1) * original.columns)
        if (command.action === 'remove') rowCells.splice(command.index, 1)
        else {
          const after = command.index === original.columns
          const base = original.cells[row * original.columns + (after ? original.columns-1 : command.index)]!
          const edit = at(after ? base.range.to : base.range.from)
          const added = edit ? authoredCells(edit, after ? ', ' : '', [[empty]], after ? '' : ', ', eol, map) : undefined
          if (!added) return reject()
          if (after) {
            added[0]!.comma = rowCells.at(-1)!.comma
            const from = map.point(edit!.range.from, -1); rowCells.at(-1)!.comma = { from, to: from+1 }
          }
          rowCells.splice(command.index, 0, ...added)
        }
        cells.push(...rowCells)
      }
      table.columns += command.action === 'insert' ? 1 : -1; table.cells = cells
    }
  }
  if (table.kind === 'literal') {
    for (const cell of table.cells) cell.structuralRevision ??= projection.revision
    if (table.header) table.header.trailingComma = !!table.cells[table.columns-1]?.comma
    const arguments_ = [...table.presentation, ...(table.header ? [table.header, ...table.cells.slice(table.columns)] : table.cells)]
    const last = arguments_.reduce((current, value) => !current || value.range.to > current.range.to ? value : current, undefined as { range: { to: number }; comma?: unknown } | undefined)
    table.trailingComma = !!last?.comma
  }
  const nodes = projection.nodes.flatMap((node): ProjectionNode[] => node === target.node ? next ? [next] : [] : [mapNode(node, map)])
  const after: Projection = { ...projection, nodes, ...moveProjectionOffsets(projection, map.point), revision: snapshot.revision+1, byteLength: projection.byteLength + edits.reduce((sum, edit) => sum + size(edit.insert) - edit.range.to + edit.range.from, 0), diagnostics: projection.diagnostics.map(value => ({ ...value, range: map.range(value.range) })) }
  if (next?.table.kind === 'literal') {
    const command = operation.kind === 'command' ? operation.command : undefined
    const row = command?.kind === 'row' && command.action === 'insert' ? command.index : target.row
    const column = command?.kind === 'row' && command.action === 'insert' ? 0 : command?.kind === 'column' && command.action === 'insert' ? command.index : target.column
    const cell = next.table.cells[Math.min(row, next.table.cells.length/next.table.columns-1) * next.table.columns + Math.min(column, next.table.columns-1)]!
    transaction.selectionAfter = { anchor: cell.contentRange.from, head: cell.contentRange.from, affinity: 'after' }
  }
  return { transaction, projection: after }
}

function replaceCell(cell: TableCell, value: EncodedCell, map: ReturnType<typeof editMapper>): TableCell {
  const from = map.point(cell.contentRange.from, -1), to = from + size(value.raw)
  return { ...cell, range: { from: from-1, to: to+1 }, contentRange: { from, to }, text: value.text, children: value.children.map(node => offsetInline(node, from)), ...(cell.comma ? { comma: map.range(cell.comma) } : {}) }
}
/** Source here was authored by this operation; exact equality guards the associated layout. */
function authoredCells(edit: RawEdit, prefix: string, rows: EncodedCell[][], suffix: string, eol: string, map: ReturnType<typeof editMapper>): TableCell[] | undefined {
  const raw = prefix + rows.map(row => row.map(value => `[${value.raw}]`).join(', ')).join(',' + eol + '  ') + suffix
  if (raw !== edit.insert) return undefined
  let offset = map.point(edit.range.from, -1) + size(prefix)
  const result: TableCell[] = []
  for (const [rowIndex, row] of rows.entries()) {
    for (const [column, value] of row.entries()) {
      const from = offset, contentFrom = from+1, contentTo = contentFrom + size(value.raw); offset = contentTo+1
      const comma = column < row.length-1 || rowIndex < rows.length-1 || suffix.startsWith(',') ? { from: offset, to: offset+1 } : undefined
      result.push({ range: { from, to: offset }, contentRange: { from: contentFrom, to: contentTo }, text: value.text, children: value.children.map(node => offsetInline(node, contentFrom)), ...(comma ? { comma } : {}) })
      if (column < row.length-1) offset += 2
    }
    if (rowIndex < rows.length-1) offset += size(',' + eol + '  ')
  }
  return result
}
function mapNode(node: ProjectionNode, map: ReturnType<typeof editMapper>): ProjectionNode {
  if (isTable(node)) return mapTableNode(node, map)
  if (node.kind === 'opaque') return { ...node, range: map.range(node.range) }
  return { ...node, range: map.range(node.range), ...(node.contentRange ? { contentRange: map.range(node.contentRange) } : {}), ...(node.prefixRange ? { prefixRange: map.range(node.prefixRange) } : {}),
    ...(node.children ? { children: node.children.map(map.inline) } : {}), ...(node.trivia ? { trivia: node.trivia.map(value => map.range(value)) } : {}),
    ...(node.media ? { media: moveMedia(node.media, map.point(node.range.from, 1) - node.range.from) } : {}) }
}
