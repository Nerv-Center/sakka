import { createCoordinates } from './source-coordinates'
import type { EncodedTable } from './table-content'
import { offsetInline } from './table-projection'
import type { ImportProvenance, LiteralTable, TableNode } from './types'
const size = (text: string) => new TextEncoder().encode(text).length

/** Author a new literal fragment and its exact maps together; never parse or normalize existing source. */
export function authorTable(data: EncodedTable, eol: string, start = 0, provenance?: ImportProvenance): { raw: string; node: TableNode } {
  let raw = '', offset = start
  const append = (text: string) => { const from = offset; raw += text; offset += size(text); return { from, to: offset } }
  append('#table('); const argsFrom = offset
  const trivia = []
  if (provenance) {
    append(eol + '  ')
    const json = JSON.stringify({ label: provenance.label, importedAt: provenance.importedAt, ...(provenance.sourceId ? { sourceId: provenance.sourceId } : {}) }).replaceAll('\u2028', '\\u2028').replaceAll('\u2029', '\\u2029')
    trivia.push(append('// Imported: ' + json)); append(eol + '  ')
  }
  append('columns: '); const columnsRange = append(String(data.rows[0]!.length)); append(',')
  const table: LiteralTable = { kind: 'literal', columns: data.rows[0]!.length, columnsRange, argsRange: { from: argsFrom, to: 0 }, trailingComma: true, presentation: [], trivia, cells: [] }
  for (const [rowIndex, row] of data.rows.entries()) {
    append(eol + '  ')
    const headerFrom = offset
    if (data.header && !rowIndex) append('table.header(')
    const headerArgsFrom = offset
    for (const [column, value] of row.entries()) {
      const from = offset; append('['); const contentRange = append(value.raw); append(']')
      const range = { from, to: offset }, children = value.children.map(node => offsetInline(node, contentRange.from))
      const cell = { range, contentRange, text: value.text, children, comma: undefined as { from: number; to: number } | undefined }
      table.cells.push(cell)
      if (column < row.length-1) { cell.comma = append(','); append(' ') }
    }
    if (data.header && !rowIndex) {
      const argsRange = { from: headerArgsFrom, to: offset }; append(')')
      const range = { from: headerFrom, to: offset }, comma = append(',')
      table.header = { range, argsRange, comma, trailingComma: false }
    } else table.cells.at(-1)!.comma = append(',')
  }
  append(eol); table.argsRange.to = offset; append(')')
  const node: TableNode = { kind: 'editable', role: 'table', range: { from: start, to: offset }, text: '', table,
    capabilities: ['tablePaste', 'tableRow', 'tableColumn', 'tableHeader', 'tableStyle', 'tableDelete'] }
  return { raw, node }
}

/** Add only missing paragraph separators around an insertion; existing separators stay byte-identical. */
export function tableInsertionPadding(body: string, at: number): { prefix: string; suffix: string; eol: string } | undefined {
  const coordinates = createCoordinates(body), offset = coordinates.rawByteToUtf16(at), eol = coordinates.paragraphSeparator(at)
  if (typeof offset !== 'number' || typeof eol !== 'string') return
  let before = 0, after = 0, cursor = offset
  while (before < 2 && cursor > 0) {
    if (body[cursor-1] === '\n') { cursor--; if (body[cursor-1] === '\r') cursor-- }
    else if (body[cursor-1] === '\r') cursor--
    else break
    before++
  }
  cursor = offset
  while (after < 2 && cursor < body.length) {
    if (body[cursor] === '\r') { cursor++; if (body[cursor] === '\n') cursor++ }
    else if (body[cursor] === '\n') cursor++
    else break
    after++
  }
  return { eol, prefix: offset ? eol.repeat(2-before) : '', suffix: eol.repeat(2-after) }
}