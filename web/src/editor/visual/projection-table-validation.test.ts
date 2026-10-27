import { describe, expect, it } from 'vitest'
import { isProjection } from './projection-validation'
import { tableFixture } from './table-test-fixtures'
import type { LiteralTable, Projection, TableCell, TableNode } from './types'
const r = (from: number, to: number) => ({ from, to })
function fixture() { return tableFixture([['Name', 'Value'], ['A', '😀']], { header: true, style: true, comment: true }) }
function synced() {
  const { projection, node } = fixture()
  node.capabilities = ['tableStyle']
  node.table = { kind: 'synced', columns: 2, columnsRange: r(15, 16), argsRange: r(7, projection.byteLength - 1),
    trailingComma: false, presentation: [], trivia: [], bindingId: '11111111-2222-4333-8444-555555555555', header: true, dataRange: r(20, projection.byteLength - 2) }
  return { projection, node }
}
function grid(count: number, columns: number, offset = 0): TableNode {
  const cells: TableCell[] = Array.from({ length: count }, (_, i) => ({ range: r(offset + 20 + i * 4, offset + 23 + i * 4), contentRange: r(offset + 21 + i * 4, offset + 22 + i * 4), text: 'x', comma: r(offset + 23 + i * 4, offset + 24 + i * 4) }))
  return { kind: 'editable', role: 'table', text: '', range: r(offset, offset + 22 + count * 4),
    capabilities: ['tablePaste', 'tableRow', 'tableColumn', 'tableHeader', 'tableStyle', 'tableDelete'],
    table: { kind: 'literal', columns, columnsRange: r(offset + 15, offset + 17), argsRange: r(offset + 7, offset + 21 + count * 4), trailingComma: true, presentation: [], trivia: [], cells } }
}
function projection(nodes: TableNode[]): Projection { return { revision: 0, mode: 'visual', byteLength: nodes.at(-1)!.range.to, nodes, diagnostics: [] } }
const cases: [string, (f: ReturnType<typeof fixture>) => void][] = [
  ['missing table', f => { delete (f.node as Partial<TableNode>).table }],
  ['missing columns', f => { delete (f.table as Partial<LiteralTable>).columns }],
  ['empty cells', f => { f.table.cells = [] }],
  ['missing presentation', f => { delete (f.table as Partial<LiteralTable>).presentation }],
  ['missing trivia', f => { delete (f.table as Partial<LiteralTable>).trivia }],
  ['wrong tag', f => { Object.assign(f.table, { kind: 'unknown' }) }],
  ['fractional columns', f => { f.table.columns = 1.5 }],
  ['too many columns', f => { f.table.columns = 65 }],
  ['zero columns', f => { f.table.columns = 0 }],
  ['nonrectangular', f => { f.table.cells.pop() }],
  ['missing trailing flag', f => { delete (f.table as Partial<LiteralTable>).trailingComma }],
  ['nonempty table text', f => { f.node.text = 'hidden' }],
  ['table children', f => { f.node.children = [] }],
  ['local node revision', f => { f.node.structuralRevision = 0 }],
  ['local cell revision', f => { f.table.cells[0]!.structuralRevision = 0 }],
  ['outside args', f => { f.table.argsRange.to = f.node.range.to + 1 }],
  ['outside columns', f => { f.table.columnsRange = r(0, 1) }],
  ['outside content', f => { f.table.cells[0]!.contentRange.to++ }],
  ['bad compact byte length', f => { f.table.cells[0]!.text = 'a' }],
  ['invalid UTF16', f => { f.table.cells[0]!.text = '\ud800' }],
  ['overlapping cells', f => { f.table.cells[1] = structuredClone(f.table.cells[0]!) }],
  ['header cell outside header', f => { f.table.header!.argsRange.to = f.table.cells[0]!.range.to }],
  ['body cell inside header', f => { f.table.header!.range.to = f.table.cells[2]!.range.to; f.table.header!.argsRange.to = f.table.header!.range.to - 1 }],
  ['missing header flag', f => { delete (f.table.header as Partial<NonNullable<LiteralTable['header']>>).trailingComma }],
  ['bad header trailing flag', f => { f.table.header!.trailingComma = false }],
  ['missing intermediate comma', f => { delete f.table.cells[0]!.comma }],
  ['missing outer comma', f => { delete f.table.header!.comma }],
  ['wide comma', f => { f.table.cells[0]!.comma!.to++ }],
  ['comma before cell', f => { f.table.cells[0]!.comma = r(7, 8) }],
  ['comma overlaps next cell', f => { f.table.cells[0]!.comma = structuredClone(f.table.cells[1]!.range); f.table.cells[0]!.comma!.to = f.table.cells[0]!.comma!.from + 1 }],
  ['outside trivia', f => { f.table.trivia.push(r(0, 1)) }],
  ['outside cell trivia', f => { f.table.cells[0]!.trivia = [r(0, 1)] }],
  ['bad style name', f => { Object.assign(f.table.presentation[0]!, { name: 'position' }) }],
  ['outside style value', f => { f.table.presentation[0]!.valueRange = r(0, 1) }],
  ['expression style', f => { Object.assign(f.table.presentation[0]!.value, { value: 'calc(2)' }) }],
  ['negative style', f => { Object.assign(f.table.presentation[0]!.value, { value: '-1' }) }],
  ['infinite style', f => { Object.assign(f.table.presentation[0]!.value, { value: 'Infinity' }) }],
  ['unnormalized style', f => { Object.assign(f.table.presentation[0]!.value, { value: '04.00' }) }],
  ['wrong style unit', f => { Object.assign(f.table.presentation[0]!.value, { unit: 'px' }) }],
  ['wrong style for property', f => { f.table.presentation[0]!.value = { kind: 'striped' } }],
]
describe('table projection wire validation', () => {
  it('accepts literal, header, and synced projections', () => {
    expect(isProjection(tableFixture([['', '0012']]).projection)).toBe(true)
    expect(isProjection(fixture().projection)).toBe(true)
    expect(isProjection(synced().projection)).toBe(true)
  })
  it('accepts exactly 20,000 compact cells without ordinary-entry charges', () => { expect(isProjection(projection([grid(20000, 20)]))).toBe(true) })
  it.each(cases)('rejects %s independently', (_, change) => { const f = fixture(); change(f); expect(isProjection(f.projection)).toBe(false) })
  it.each([[1001, 1], [20020, 20]])('rejects %i cells in %i columns', (count, columns) => { expect(isProjection(projection([grid(count, columns)]))).toBe(false) })
  it('shares the cell budget across tables', () => { expect(isProjection(projection([grid(10020, 20), grid(10000, 20, 50000)]))).toBe(false) })
  it('rejects over 16 KiB UTF8 in one compact cell', () => { expect(isProjection(tableFixture([['😀'.repeat(4097)]]).projection)).toBe(false) })
  it.each(['replace', 'tableRow', 'tableDelete'])('rejects synced capability %s', capability => { const f = synced(); Object.assign(f.node, { capabilities: [capability] }); expect(isProjection(f.projection)).toBe(false) })
  it.each(['bindingId', 'header', 'dataRange'])('requires synced %s', key => { const f = synced(); delete (f.node.table as unknown as Record<string, unknown>)[key]; expect(isProjection(f.projection)).toBe(false) })
  it('rejects noncanonical binding UUIDs', () => { const f = synced(); Object.assign(f.node.table, { bindingId: '11111111-2222-4333-ABCD-555555555555' }); expect(isProjection(f.projection)).toBe(false) })
  it('validates rich cell maps and safe links', () => {
    const f = tableFixture([['😀']]); const cell = f.table.cells[0]!
    cell.children = [{ kind: 'text', range: cell.contentRange, text: '😀', maps: [{ kind: 'identity', range: cell.contentRange, display: r(0, 2) }], marks: [] }]
    expect(isProjection(f.projection)).toBe(true)
    const run = cell.children[0]!
    if (run.kind !== 'text') throw new Error('text fixture')
    run.maps[0]!.display.to = 1
    expect(isProjection(f.projection)).toBe(false)
    run.maps[0]!.display.to = 2
    run.marks = [{ kind: 'link', range: cell.contentRange, contentRange: cell.contentRange, href: 'javascript:alert(1)' }]
    expect(isProjection(f.projection)).toBe(false)
  })
  it('rejects table data on a non-table node', () => { const f = fixture(); Reflect.deleteProperty(f.node, 'role'); expect(isProjection(f.projection)).toBe(false) })
  it('rejects a synced spread outside its arguments', () => { const f = synced(); Object.assign(f.node.table, { dataRange: r(0, 1) }); expect(isProjection(f.projection)).toBe(false) })
  it('rejects a synced table with literal cells', () => { const f = synced(); Object.assign(f.node.table, { cells: [] }); expect(isProjection(f.projection)).toBe(false) })
  it.each([
    ['stroke', { kind: 'none' }], ['stroke', { kind: 'gridStroke' }], ['fill', { kind: 'none' }],
    ['fill', { kind: 'striped' }], ['fill', { kind: 'color', value: '#abcdef' }], ['fill', { kind: 'color', value: '#abc' }],
    ['fill', { kind: 'luma', value: '100' }], ['align', { kind: 'align', value: 'center' }],
    ['gutter', { kind: 'length', value: '0.000000001', unit: 'cm' }],
  ])('accepts approved %s presentation', (name, value) => { const f = fixture(); Object.assign(f.table.presentation[0]!, { name, value }); expect(isProjection(f.projection)).toBe(true) })
  it.each([
    ['fill', { kind: 'color', value: '#ABC' }], ['fill', { kind: 'color', value: 'red;position:fixed' }],
    ['fill', { kind: 'luma', value: '101' }], ['align', { kind: 'align', value: 'justify' }],
    ['stroke', { kind: 'length', value: '1001', unit: 'pt' }], ['stroke', { kind: 'length', value: '1e2', unit: 'pt' }],
  ])('rejects malformed %s presentation', (name, value) => { const f = fixture(); Object.assign(f.table.presentation[0]!, { name, value }); expect(isProjection(f.projection)).toBe(false) })
  it('rejects opaque table payloads', () => { const f = fixture(); Object.assign(f.node, { kind: 'opaque', reason: 'unsupported' }); expect(isProjection(f.projection)).toBe(false) })
  it('checks link schemes independently of source-size limits', () => {
    const f = tableFixture([['a'.repeat(100)]]), cell = f.table.cells[0]!
    const mark = { kind: 'link' as const, range: cell.contentRange, contentRange: cell.contentRange, href: 'https://example.test' }
    cell.children = [{ kind: 'text', range: cell.contentRange, text: cell.text, maps: [{ kind: 'identity', range: cell.contentRange, display: r(0, 100) }], marks: [mark] }]
    expect(isProjection(f.projection)).toBe(true)
    mark.href = 'javascript:alert(1)'
    expect(isProjection(f.projection)).toBe(false)
  })
  it('rejects rich-cell text that differs from its children', () => {
    const f = tableFixture([['a']]), cell = f.table.cells[0]!
    cell.children = [{ kind: 'text', range: cell.contentRange, text: 'a', maps: [{ kind: 'identity', range: cell.contentRange, display: r(0, 1) }], marks: [] }]
    cell.text = 'b'
    expect(isProjection(f.projection)).toBe(false)
  })
  it('rejects duplicate style properties', () => { const f = fixture(); f.table.presentation.push(structuredClone(f.table.presentation[0]!)); expect(isProjection(f.projection)).toBe(false) })
  it('budgets nested cell metadata', () => { const f = fixture(); f.table.cells[0]!.trivia = Array.from({ length: 65537 }, () => f.table.cells[0]!.contentRange); expect(isProjection(f.projection)).toBe(false) })
})
