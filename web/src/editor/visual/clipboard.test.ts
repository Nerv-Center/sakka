import { describe, expect, it } from 'vitest'
import { parseClipboardTable, TABLE_LIMITS, type ParsedTable, type TableLimits } from './clipboard'

const textCell = (text: string) => text ? [{ kind: 'text', text }] : []
const table = (rows: string[][], header = false) => ({ rows: rows.map(row => row.map(textCell)), header })
const parse = (text: string, limits = TABLE_LIMITS) => parseClipboardTable({ text }, limits)
const html = (html: string, limits = TABLE_LIMITS) => parseClipboardTable({ html, text: 'fallback' }, limits)
const error = (code: string) => expect.objectContaining({ kind: 'error', code })

describe('bounded clipboard tables', () => {
  it('preserves a 2 by 4 TSV as literal strings', () => {
    expect(parse('0012\t2026-10-27\t=SUM(A1)\t😀\r\n#eval("x")\t9007199254740993\t é \t')).toEqual(table([
      ['0012', '2026-10-27', '=SUM(A1)', '😀'], ['#eval("x")', '9007199254740993', ' é ', ''],
    ]))
  })
  it('preserves quoted CSV quotes and embedded separators exactly', () => {
    expect(parse('\ufeff"a,b","say ""hi""","a\r\nb\rc\nd"\r\nx,y,z\r\n')).toEqual(table([
      ['a,b', 'say "hi"', 'a\r\nb\rc\nd'], ['x', 'y', 'z'],
    ]))
    expect(parse('"a\tb"\t"a,b"')).toEqual(table([['a\tb', 'a,b']]))
    expect(parse('a,b\n"c\td",e')).toEqual(table([['a', 'b'], ['c\td', 'e']]))
  })
  it('defines empty input, empty fields, BOM and terminal-record rules', () => {
    expect(parse('')).toEqual(error('empty'))
    expect(parse('\ufeff')).toEqual(error('empty'))
    expect(parse('""')).toEqual(table([['']]))
    expect(parse(',\n,\n')).toEqual(table([['', ''], ['', '']]))
    expect(parse('a\n\n')).toEqual(table([['a'], ['']]))
    expect(parse('x\ufeff')).toEqual(table([['x\ufeff']]))
    expect(parse('name,value\na,1')).toEqual(table([['name', 'value'], ['a', '1']]))
  })
  it.each(['"unterminated', 'a"b,c', '"a"tail,b', 'a,b\nc'])('rejects malformed CSV or ragged input: %s', value => {
    expect(parse(value)).toEqual(error(value === 'a,b\nc' ? 'shape' : 'syntax'))
  })
  it('extracts only semantic inline formatting, not pasted styles or executable content', () => {
    expect(html('<table style="color:red"><thead><tr><th><b>A</b></th><th>B</th></tr></thead><tbody><tr><td><span style="font-size:99px"><strong>x<em>y</em></strong></span><script>globalThis.pwned=true</script><style>td{color:red}</style></td><td><a onclick="evil()" href="https://example.com/a?q=1&amp;b=2"><code>z</code></a><br>😀</td></tr></tbody></table>')).toEqual({
      header: true,
      rows: [
        [[{ kind: 'strong', children: textCell('A') }], textCell('B')],
        [[{ kind: 'strong', children: [textCell('x')[0], { kind: 'emphasis', children: textCell('y') }] }], [
          { kind: 'link', href: 'https://example.com/a?q=1&b=2', children: [{ kind: 'code', children: textCell('z') }] },
          { kind: 'break' }, { kind: 'text', text: '😀' },
        ]],
      ],
    })
    expect((globalThis as Record<string, unknown>).pwned).toBeUndefined()
    expect(html('<table><tr><td><p>a</p><p>b</p></td></tr></table>')).toEqual({ header: false, rows: [[[...textCell('a'), { kind: 'break' }, ...textCell('b')]]] })
  })
  it('detects a first th row, keeps empty cells, and falls back only when HTML has no table', () => {
    expect(html('<table><tr><th>A</th><th></th></tr><tr><td></td><td>b</td></tr></table>')).toEqual(table([['A', ''], ['', 'b']], true))
    expect(html('<table><tr><td>A</td><th>B</th></tr></table>')).toEqual(error('unsupported'))
    expect(html('<table></table>')).toEqual(error('empty'))
    expect(html('<b>Not a table</b>')).toEqual(table([['fallback']]))
  })
  it.each([
    '<table><tr><td colspan="2">a</td></tr></table>',
    '<table><tr><td rowspan="0">a</td></tr></table>',
    '<table><tr><td><table><tr><td>x</td></tr></table></td></tr></table>',
    '<table><tr><td>a</td></tr></table><table><tr><td>b</td></tr></table>',
    '<table><tr><td>a</td><td>b</td></tr><tr><td>c</td></tr></table>',
    '<table><tr><td><img src="https://example.com/track"></td></tr></table>',
    '<table><tr><td><svg onload="evil()"></svg></td></tr></table>',
    '<table><tr><td><iframe src="https://example.com"></iframe></td></tr></table>',
    '<table><tr><td><input value="secret"></td></tr></table>',
  ])('rejects unsupported layouts rather than flattening them: %s', value => {
    expect(html(value)).toEqual(expect.objectContaining({ kind: 'error' }))
  })
  it.each(['javascript:alert(1)', 'java&#x0a;script:alert(1)', 'data:text/html,hi', '//evil.test/x', 'file:///C:/secret', 'https://user:pass@example.com', ' https://example.com', '/relative'])('rejects unsafe or ambiguous link URLs: %s', href => {
    expect(html(`<table><tr><td><a href="${href}">x</a></td></tr></table>`)).toEqual(error('unsafe_url'))
  })
  it('retains safe links literally and never decodes their percent escapes', () => {
    const result = html('<table><tr><td><a href="https://example.com/%2F">x</a></td></tr></table>') as ParsedTable
    expect(result.rows[0]?.[0]).toEqual([{ kind: 'link', href: 'https://example.com/%2F', children: textCell('x') }])
  })
  it('rejects malformed Unicode instead of replacing cell data', () => {
    expect(parse('\ud800')).toEqual(error('syntax'))
  })
  it.each<[keyof TableLimits, string, number]>([
    ['maxInputBytes', 'a,b', 3], ['maxRows', 'a\nb', 2], ['maxColumns', 'a,b', 2],
    ['maxCells', 'a,b\nc,d', 4], ['maxCellBytes', '😀', 4],
  ])('accepts the exact %s boundary and rejects one below it', (key, text, boundary) => {
    expect(parse(text, { ...TABLE_LIMITS, [key]: boundary })).not.toHaveProperty('kind', 'error')
    expect(parse(text, { ...TABLE_LIMITS, [key]: boundary - 1 })).toEqual(error('limit'))
  })
  it('enforces decoded HTML bytes and formatting-independent UTF-8 cell bytes', () => {
    expect(html('<table><tr><td>&#x1f600;</td></tr></table>', { ...TABLE_LIMITS, maxCellBytes: 4 })).toEqual(table([['😀']]))
    expect(html('<table><tr><td><b>😀</b><br>x</td></tr></table>', { ...TABLE_LIMITS, maxCellBytes: 5 })).toEqual(error('limit'))
    expect(html('<table><tr><td>x</td></tr></table>', { ...TABLE_LIMITS, maxInputBytes: 5 })).toEqual(error('limit'))
  })
  it('enforces all global hard caps even if the caller supplies larger limits', () => {
    const expanded: TableLimits = { maxInputBytes: 2097152, maxRows: 2000, maxColumns: 128, maxCells: 40000, maxCellBytes: 32768 }
    expect(parse('x'.repeat(16385), expanded)).toEqual(error('limit'))
    expect(parse(Array(65).fill('').join(','), expanded)).toEqual(error('limit'))
    expect(parse(Array(1001).fill('x').join('\n'), expanded)).toEqual(error('limit'))
    expect(parse(Array(313).fill(Array(64).fill('x').join(',')).join('\n'), expanded)).toEqual(error('limit'))
    expect(parse('x'.repeat(1048577), expanded)).toEqual(error('limit'))
  })
  it('accepts exact hard row, column, cell and byte boundaries without truncation', () => {
    expect((parse('x'.repeat(16384)) as ParsedTable).rows[0]?.[0]).toEqual(textCell('x'.repeat(16384)))
    expect((parse(Array(1000).fill('x').join('\n')) as ParsedTable).rows).toHaveLength(1000)
    expect((parse(Array(64).fill('x').join(',')) as ParsedTable).rows[0]).toHaveLength(64)
    expect((parse(Array(1000).fill(Array(20).fill('x').join(',')).join('\n')) as ParsedTable).rows.flat()).toHaveLength(20000)
    const exact = Array(64).fill('x'.repeat(16383)).join(',') + '\n'
    expect(new TextEncoder().encode(exact)).toHaveLength(1048576)
    expect((parse(exact) as ParsedTable).rows[0]).toHaveLength(64)
  })
  it('rejects invalid caller limits and excessive HTML nesting', () => {
    expect(parse('a', { ...TABLE_LIMITS, maxRows: Number.NaN })).toEqual(error('limit'))
    expect(parse('a', { ...TABLE_LIMITS, maxColumns: -1 })).toEqual(error('limit'))
    expect(html('<table><tr><td>' + '<b>'.repeat(100) + 'x' + '</b>'.repeat(100) + '</td></tr></table>')).toEqual(error('unsupported'))
  })
})
