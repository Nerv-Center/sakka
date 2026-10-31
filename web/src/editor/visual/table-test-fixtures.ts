import { createSourceSession } from './source-session'
import type { DocumentDraft } from './document-types'
import type { LiteralTable, Projection, TableNode, TableSelection } from './types'
export const byteLength = (text: string) => new TextEncoder().encode(text).length
export function tableFixture(rows: string[][], options: { header?: boolean; prefix?: string; suffix?: string; style?: boolean; comment?: boolean; columnsToken?: string } = {}) {
  let body = options.prefix ?? ''
  const add = (text: string) => { const from = byteLength(body); body += text; return { from, to: byteLength(body) } }
  const from = byteLength(body); add('#table(')
  const argsFrom = byteLength(body); add('columns: ')
  const columnsRange = add(options.columnsToken ?? String(rows[0]!.length)); add(',')
  const table: LiteralTable = { kind: 'literal', columns: rows[0]!.length, columnsRange, argsRange: { from: argsFrom, to: 0 }, trailingComma: true, presentation: [], trivia: [], cells: [] }
  if (options.style) {
    add('\r\n  '); const start = byteLength(body); add('inset: '); const valueRange = add('4pt')
    const range = { from: start, to: byteLength(body) }, comma = add(',')
    table.presentation.push({ name: 'inset', range, valueRange, comma, value: { kind: 'length', value: '4', unit: 'pt' } })
  }
  if (options.comment) { add('\r\n  '); table.trivia.push(add('/* keep styling */')) }
  for (const [row, cells] of rows.entries()) {
    add('\r\n  ')
    let headerStart = 0, headerArgs = 0
    if (row === 0 && options.header) { headerStart = byteLength(body); add('table.header('); headerArgs = byteLength(body) }
    for (const text of cells) {
      const cellStart = byteLength(body); add('['); const contentRange = add(text); add(']')
      const range = { from: cellStart, to: byteLength(body) }, comma = add(',')
      table.cells.push({ range, contentRange, text, comma }); add(' ')
    }
    if (row === 0 && options.header) {
      const argsRange = { from: headerArgs, to: byteLength(body) }; add(')')
      const range = { from: headerStart, to: byteLength(body) }, comma = add(',')
      table.header = { range, argsRange, comma, trailingComma: true }
    }
  }
  add('\r\n'); table.argsRange.to = byteLength(body); add(')')
  const node: TableNode = { kind: 'editable', role: 'table', range: { from, to: byteLength(body) }, text: '', table, capabilities: ['tablePaste', 'tableRow', 'tableColumn', 'tableHeader', 'tableStyle', 'tableDelete'] }
  add(options.suffix ?? '')
  const projection: Projection = { revision: 0, mode: 'visual', canAppendTable: true, byteLength: byteLength(body), diagnostics: [], nodes: [node] }
  const selection = (row = 0, column = 0): TableSelection => ({ revision: 0, node, row, column })
  return { body, node, table, projection, selection }
}
export function tableSession(body: string) {
  const document: DocumentDraft = { body, frontmatter: { raw: '# retained', bodySeparator: '\r\n\r\n' }, tableSources: [],
    metadata: { title: 'Table', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null, visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
  return createSourceSession(document)
}
