import { describe, expect, it } from 'vitest'
import { parseClipboardTable, TABLE_LIMITS, type ParsedTable } from './clipboard'
import { planImportTable, planTableCommand, planTablePaste } from './table-commands'
import type { DocumentTransaction, EditRejected, SourceSession } from './document-types'
import { tableFixture, tableSession } from './table-test-fixtures'
import { encodeTableInput, type EncodedTable } from './table-content'
const parse = (text: string, html?: string) => parseClipboardTable({ text, html }, TABLE_LIMITS) as ParsedTable
function apply(owner: SourceSession, plan: DocumentTransaction | EditRejected) {
  expect(plan).not.toHaveProperty('kind', 'rejected')
  const result = owner.transact(plan as DocumentTransaction)
  expect(result.kind).toBe('applied')
  return owner.snapshot().document.body
}
describe('guarded literal table commands', () => {
  it('pastes a 2 by 4 rectangle at the edge, expanding right/down and retaining surrounding bytes and style', () => {
    const f = tableFixture([['A', 'B'], ['C', 'D']], { prefix: 'before😀\n\n', suffix: '\r\n\r\nafter', style: true, comment: true })
    const owner = tableSession(f.body), input = parse('0012\t2026-10-27\t=SUM(A1)\t#x\r\n😀\t[ok]\tleft\tright')
    const plan = planTablePaste(f.selection(1, 1), input, owner.snapshot())
    const body = apply(owner, plan)
    expect(body.startsWith('before😀\n\n#table(columns: 5,')).toBe(true)
    expect(body.endsWith(')\r\n\r\nafter')).toBe(true)
    expect(body).toContain('inset: 4pt,\r\n  /* keep styling */')
    expect(body).toContain('[A], [B], [], [], [],')
    expect(body).toContain('[C], [0012], [2026-10-27], [\\=SUM(A1)], [\\#x],')
    expect(body).toContain('[], [😀], [\\[ok\\]], [left], [right]')
    expect(owner.undo()?.document.body).toBe(f.body)
  })
  it('replaces only the selected content block for an interior single-cell paste', () => {
    const f = tableFixture([['A', 'B'], ['C', 'D']], { header: true, comment: true }), owner = tableSession(f.body)
    const plan = planTablePaste(f.selection(1, 0), parse('new'), owner.snapshot())
    expect(plan).toMatchObject({ edits: [{ range: f.table.cells[2]!.contentRange, expected: 'C', insert: 'new' }] })
    expect(apply(owner, plan)).toBe(f.body.replace('[C]', '[new]'))
  })
  it('imports supported rich marks, linebreaks and metacharacters as literal source with no binding', () => {
    const owner = tableSession('intro\r\n'), original = owner.snapshot().document
    const input = parse('', '<table><tr><th><b>A</b></th><th><em>B</em></th></tr><tr><td><a href="https://example.com/q?a=1&amp;b=2">link</a><br>😀</td><td><code>=SUM(A1)</code></td></tr></table>')
    const body = apply(owner, planImportTable(input, { label: 'Data */\n#evil()', importedAt: '2026-10-27T00:00:00Z' }, owner.snapshot()))
    expect(body).toContain('table.header([*A*], [_B_])')
    expect(body).toContain('[#link("https://example.com/q?a=1&b=2")[link]#linebreak()😀]')
    expect(body).toContain('[`=SUM(A1)`]')
    expect(body).toContain('\r\n\r\n#table(')
    expect(owner.snapshot().document.tableSources).toEqual([])
    expect(owner.snapshot().document.frontmatter).toEqual(original.frontmatter)
    expect(owner.undo()?.document).toEqual(original)
  })
  it('keeps quoted CSV newlines, escaped quotes and empty cells as literal display values', () => {
    const owner = tableSession('')
    const body = apply(owner, planImportTable(parse('"a\r\nb","said ""yes""",\r\n0012,=SUM(A1),2026-10-27'), undefined, owner.snapshot()))
    expect(body).toContain('[a#linebreak()b], [said "yes"], []')
    expect(body).toContain('[0012], [\\=SUM(A1)], [2026-10-27]')
  })
  it('inserts and removes rows or columns using argument boundaries, preserving comments and header wrappers', () => {
    for (const command of [{ kind: 'row', action: 'insert', index: 1 }, { kind: 'column', action: 'insert', index: 1 }, { kind: 'row', action: 'remove', index: 1 }, { kind: 'column', action: 'remove', index: 1 }] as const) {
      const f = tableFixture([['A', 'B'], ['C', 'D']], { header: true, comment: true }), owner = tableSession(f.body)
      const body = apply(owner, planTableCommand(f.selection(1, 0), command, owner.snapshot()))
      expect(body).toContain('/* keep styling */')
      expect(body).toContain('table.header(')
      if (command.kind === 'column') expect(body).toContain(`columns: ${command.action === 'insert' ? 3 : 1}`)
      expect(owner.undo()?.document.body).toBe(f.body)
    }
  })
  it('wraps the first row as a header without rewriting cells and removes exact wrapper delimiters', () => {
    const f = tableFixture([['A', 'B'], ['C', 'D']]), owner = tableSession(f.body)
    expect(apply(owner, planTableCommand(f.selection(), { kind: 'header', enabled: true }, owner.snapshot()))).toContain('table.header([A], [B]),')
    const headed = tableFixture([['A', 'B'], ['C', 'D']], { header: true }), second = tableSession(headed.body)
    const body = apply(second, planTableCommand(headed.selection(), { kind: 'header', enabled: false }, second.snapshot()))
    expect(body).not.toContain('table.header')
    expect(body).not.toContain(', ,')
    expect(body).toContain('[A], [B], ')
  })
  it('updates only the proved style values and can delete exactly one whole table', () => {
    const f = tableFixture([['A']], { prefix: 'lead\n\n', suffix: '\r\nend', style: true, comment: true }), owner = tableSession(f.body)
    const body = apply(owner, planTableCommand(f.selection(), { kind: 'style', preset: 'striped' }, owner.snapshot()))
    expect(body).toContain('fill: (x, y) => if calc.odd(y) { luma(96%) }')
    expect(body).toContain('stroke: 0.5pt + luma(78%)')
    expect(body).toContain('inset: 4pt,\r\n  /* keep styling */')
    const other = tableSession(f.body)
    expect(apply(other, planTableCommand(f.selection(), { kind: 'delete' }, other.snapshot()))).toBe('lead\n\n\r\nend')
  })
  it('rejects stale commands, read-only data, comments inside replaced cells, last-row removal and malformed input without mutation', () => {
    const f = tableFixture([['A']]), owner = tableSession(f.body)
    expect(planTablePaste({ ...f.selection(), revision: 1 }, parse('x'), owner.snapshot())).toMatchObject({ code: 'stale_revision' })
    expect(planTableCommand(f.selection(), { kind: 'row', action: 'remove', index: 0 }, owner.snapshot())).toMatchObject({ kind: 'rejected' })
    expect(planTablePaste(f.selection(), { header: false, rows: [[[]], [[], []]] }, owner.snapshot())).toMatchObject({ kind: 'rejected' })
    expect(planTablePaste(f.selection(), parse('x'.repeat(TABLE_LIMITS.maxCellBytes + 1)), owner.snapshot())).toMatchObject({ kind: 'rejected' })
    f.table.cells[0]!.trivia = [f.table.cells[0]!.contentRange]
    expect(planTablePaste(f.selection(), parse('x'), owner.snapshot())).toMatchObject({ kind: 'rejected' })
    expect(owner.snapshot().document.body).toBe(f.body)
  })
  it('accepts the exact empty-cell and dimension limits while rejecting one over each bound', () => {
    const owner = tableSession(''), cells = (width: number, height: number): ParsedTable => ({ header: false, rows: Array.from({ length: height }, () => Array.from({ length: width }, () => [])) })
    expect(planImportTable(cells(20, 1000), undefined, owner.snapshot())).not.toHaveProperty('kind', 'rejected')
    for (const value of [cells(21, 1000), cells(1, 1001), cells(65, 1), { rows: [[[ { kind: 'text' as const, text: '\ud800' } ]]], header: false }]) {
      expect(planImportTable(value, undefined, owner.snapshot())).toMatchObject({ kind: 'rejected' })
    }
  })
  it('retains whitespace at adjacent rich-run boundaries without allowing source whitespace collapse', () => {
    const input: ParsedTable = { header: false, rows: [[[{ kind: 'text', text: 'a ' }, { kind: 'text', text: ' b' }], [{ kind: 'strong', children: [{ kind: 'text', text: ' padded ' }] }]]] }
    const owner = tableSession(''), result = apply(owner, planImportTable(input, undefined, owner.snapshot()))
    expect(result).toContain('[a \\u{20}b]')
    expect(result).toContain('[* padded *]')
  })

  it('keeps link text at a content block start from becoming a list or enum marker', () => {
    for (const [text, stored] of [['- a', '\\- a'], ['1. a', '1\\. a']] as const) {
      const input: ParsedTable = { header: false, rows: [[[{ kind: 'link', href: 'https://x', children: [{ kind: 'text', text }] }]]] }
      const encoded = encodeTableInput(input)
      expect(encoded).not.toHaveProperty('code')
      const cell = (encoded as EncodedTable).rows[0]![0]!
      expect(cell.raw).toBe(`#link("https://x")[${stored}]`)
      expect(cell.text).toBe(text)
      const owner = tableSession(''), result = apply(owner, planImportTable(input, undefined, owner.snapshot()))
      expect(result).toContain(`[#link("https://x")[${stored}]]`)
    }
  })
  it('rejects a style replacement that would erase comments inside its proved value', () => {
    const body = '#table(columns: 1, fill: luma(/* retained */96%), [A])', owner = tableSession(body)
    const f = tableFixture([['A']]), from = body.indexOf('[A]'), valueFrom = body.indexOf('luma('), valueTo = body.indexOf('),')+1, commentFrom = body.indexOf('/*')
    f.node.range.to = body.length; f.table.argsRange.to = body.length-1; f.table.trailingComma = false
    f.table.cells = [{ range: { from, to: from+3 }, contentRange: { from: from+1, to: from+2 }, text: 'A' }]
    f.table.trivia = [{ from: commentFrom, to: commentFrom+'/* retained */'.length }]
    f.table.presentation = [{ name: 'fill', range: { from: body.indexOf('fill:'), to: valueTo }, valueRange: { from: valueFrom, to: valueTo }, value: { kind: 'luma', value: '96' }, comma: { from: valueTo, to: valueTo+1 } }]
    expect(planTableCommand(f.selection(), { kind: 'style', preset: 'simple' }, owner.snapshot())).toMatchObject({ code: 'unsupported_edit' })
    expect(owner.snapshot().document.body).toBe(body)
  })

  it('rejects empty or ambiguous code formatting instead of authoring unsupported raw delimiters', () => {
    const owner = tableSession('')
    for (const cell of [[{ kind: 'strong' as const, children: [] }], [{ kind: 'code' as const, children: [{ kind: 'text' as const, text: '`' }] }]]) {
      expect(planImportTable({ header: false, rows: [[cell]] }, undefined, owner.snapshot())).toMatchObject({ code: 'unsupported_edit' })
    }
  })

  it('coalesces adjacent equal rich spans into one unambiguous Typst wrapper', () => {
    const owner = tableSession(''), input = parse('', '<table><tr><td><b>A</b><b>B</b></td><td><i>C</i><i>D</i></td><td><code>E</code><code>F</code></td><td><a href="https://example.com">G</a><a href="https://example.com">H</a></td></tr></table>')
    const body = apply(owner, planImportTable(input, undefined, owner.snapshot()))
    expect(body).toContain('[*AB*], [_CD_], [`EF`], [#link("https://example.com")[GH]]')
  })

  it('does not move interleaved table options into a header wrapper', () => {
    for (const body of ['#table(columns: 2, [A], fill: none, [B])', '#table([A], columns: 2, [B])']) {
      const f = tableFixture([['A', 'B']]), owner = tableSession(body), columnAt = body.indexOf('2')
      f.node.range = { from: 0, to: body.length }; f.table.argsRange = { from: 7, to: body.length-1 }
      f.table.columnsRange = { from: columnAt, to: columnAt+1 }; f.table.trailingComma = false
      f.table.cells = ['A', 'B'].map(text => { const from = body.indexOf(`[${text}]`); return { range: { from, to: from+3 }, contentRange: { from: from+1, to: from+2 }, text, ...(text === 'A' ? { comma: { from: from+3, to: from+4 } } : {}) } })
      if (body.includes('fill:')) { const from = body.indexOf('fill:'); f.table.presentation = [{ name: 'fill', range: { from, to: from+10 }, valueRange: { from: from+6, to: from+10 }, value: { kind: 'none' }, comma: { from: from+10, to: from+11 } }] }
      expect(planTableCommand(f.selection(), { kind: 'header', enabled: true }, owner.snapshot())).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
      expect(owner.snapshot().document.body).toBe(body)
    }
  })

  it('retains a CST-proved hexadecimal column spelling during an interior paste', () => {
    const f = tableFixture([['A', 'B']], { columnsToken: '0x2' }), owner = tableSession(f.body)
    expect(apply(owner, planTablePaste(f.selection(), parse('new'), owner.snapshot()))).toBe(f.body.replace('[A]', '[new]'))
  })

  it('bounds complex literal maps independently of compact cell count', () => {
    const owner = tableSession('')
    const complex: ParsedTable = { header: false, rows: [Array.from({ length: 17 }, () => [{ kind: 'text', text: '#'.repeat(1000) }])] }
    const result = planImportTable(complex, undefined, owner.snapshot())
    expect('code' in result ? result.code : undefined).toBe('limit')
    const compact: ParsedTable = { header: false, rows: Array.from({ length: 1000 }, () => Array.from({ length: 20 }, () => [{ kind: 'text', text: 'X' }])) }
    expect(planImportTable(compact, undefined, owner.snapshot())).not.toHaveProperty('kind', 'rejected')
  })
  it('accepts exact cell and aggregate UTF-8 limits and rejects one byte over', () => {
    const owner = tableSession(''), cell = (text: string) => [{ kind: 'text' as const, text }]
    const maximum = cell('x'.repeat(TABLE_LIMITS.maxCellBytes))
    expect(planImportTable({ header: false, rows: [Array.from({ length: 64 }, () => maximum)] }, undefined, owner.snapshot())).not.toHaveProperty('kind', 'rejected')
    expect(planImportTable({ header: false, rows: [[cell('x'.repeat(TABLE_LIMITS.maxCellBytes+1))]] }, undefined, owner.snapshot())).toMatchObject({ code: 'limit' })
    expect(planImportTable({ header: false, rows: [Array.from({ length: 64 }, () => maximum), [cell('x'), ...Array.from({ length: 63 }, () => [])]] }, undefined, owner.snapshot())).toMatchObject({ code: 'limit' })
  })

})
