/** Bounded clipboard extraction. Values stay literal strings; no document mutation occurs here. */
export interface TableLimits {
  maxInputBytes: number
  maxRows: number
  maxColumns: number
  maxCells: number
  maxCellBytes: number
}

/** Callers may lower these ceilings, but cannot raise them. Bytes mean UTF-8. */
export const TABLE_LIMITS: Readonly<TableLimits> = Object.freeze({
  maxInputBytes: 1048576, maxRows: 1000, maxColumns: 64, maxCells: 20000, maxCellBytes: 16384,
})

export type InlineRun =
  | { kind: 'text'; text: string }
  | { kind: 'break' }
  | { kind: 'strong'; children: InlineRun[] }
  | { kind: 'emphasis'; children: InlineRun[] }
  | { kind: 'code'; children: InlineRun[] }
  | { kind: 'link'; href: string; children: InlineRun[] }
export type RichCell = InlineRun[]
export interface ParsedTable { rows: RichCell[][]; header: boolean }
export type TableInputReason =
  | 'inputTooLarge'
  | 'invalidUnicode'
  | 'cellTooLarge'
  | 'unequalRows'
  | 'tooLarge'
  | 'noData'
  | 'tooManyColumns'
  | 'textAfterQuote'
  | 'partialQuote'
  | 'unterminatedQuote'
  | 'unsafeLink'
  | 'nestedFormatting'
  | 'unsupportedContent'
  | 'unsupportedLayout'
  | 'multipleTables'
  | 'unsupportedRowLayout'
  | 'tooManyRows'
  | 'unsupportedColumns'
  | 'noRows'
  | 'unsupportedCells'
  | 'headerRow'
  | 'tooManyColumnsOrCells'
  | 'mergedCells'
  | 'invalidLimits'
  | 'unparsable'
export interface TableInputError {
  kind: 'error'
  code: 'empty' | 'syntax' | 'shape' | 'unsupported' | 'unsafe_url' | 'limit'
  reason: TableInputReason
  message: string
}

const encoder = new TextEncoder()
const ignored = new Set(['SCRIPT', 'STYLE', 'META', 'LINK'])
const inline = new Set(['SPAN', 'FONT', 'B', 'STRONG', 'I', 'EM', 'CODE', 'A', 'BR', 'P', 'DIV'])

function fail(code: TableInputError['code'], reason: TableInputReason, message: string): never {
  throw { kind: 'error', code, reason, message } satisfies TableInputError
}

function byteLength(value: string): number { return encoder.encode(value).length }

function checkInput(value: string, limits: TableLimits): void {
  // Every UTF-16 code unit costs at least one UTF-8 byte (a pair costs four).
  if (value.length > limits.maxInputBytes || byteLength(value) > limits.maxInputBytes) {
    fail('limit', 'inputTooLarge', 'Clipboard input exceeds the size limit.')
  }
  for (let i = 0; i < value.length; i++) {
    const unit = value.charCodeAt(i)
    if (unit >= 0xd800 && unit <= 0xdbff) {
      const next = value.charCodeAt(++i)
      if (!(next >= 0xdc00 && next <= 0xdfff)) fail('syntax', 'invalidUnicode', 'Clipboard contains invalid Unicode.')
    } else if (unit >= 0xdc00 && unit <= 0xdfff) fail('syntax', 'invalidUnicode', 'Clipboard contains invalid Unicode.')
  }
}

function checkCell(text: string, limits: TableLimits): void {
  if (byteLength(text) > limits.maxCellBytes) fail('limit', 'cellTooLarge', 'A table cell exceeds the size limit.')
}

function appendRow(rows: RichCell[][], row: RichCell[], limits: TableLimits): void {
  if (!row.length || (rows[0] && row.length !== rows[0].length)) fail('shape', 'unequalRows', 'Table rows must have equal widths.')
  if (row.length > limits.maxColumns || rows.length >= limits.maxRows || (rows.length + 1) * row.length > limits.maxCells) {
    fail('limit', 'tooLarge', 'Table exceeds the row, column or cell limit.')
  }
  rows.push(row)
}

function plainCell(text: string): RichCell { return text ? [{ kind: 'text', text }] : [] }

/** Tabs outside quoted fields select TSV; otherwise CSV. Quoted tabs never select TSV. */
function delimiterFor(text: string): ',' | '\t' {
  let quoted = false
  let fieldStart = true
  for (let i = 0; i < text.length; i++) {
    const char = text[i]
    if (quoted) {
      if (char === '"') {
        if (text[i + 1] === '"') i++
        else quoted = false
      }
    } else if (char === '"' && fieldStart) {
      quoted = true
      fieldStart = false
    } else {
      if (char === '\t') return '\t'
      fieldStart = char === ',' || char === '\n' || char === '\r'
    }
  }
  return ','
}

/** One leading BOM is removed. A final record separator is not an extra row.
 * Blank records and trailing fields are cells; plain input never implies a header.
 * Quotes must enclose whole fields; bare quotes are literal only in TSV.
 * Quoted CR, LF and CRLF, spaces and all Unicode remain unchanged.
 */
function parseDelimited(input: string, limits: TableLimits): ParsedTable {
  const text = input.startsWith('\ufeff') ? input.slice(1) : input
  if (!text) fail('empty', 'noData', 'Clipboard contains no table data.')
  const delimiter = delimiterFor(text)
  const rows: RichCell[][] = []
  let row: RichCell[] = []
  let value = ''
  let state: 'start' | 'plain' | 'quoted' | 'closed' = 'start'
  let endedRecord = false
  function finishCell() {
    checkCell(value, limits)
    if (row.length >= limits.maxColumns) fail('limit', 'tooManyColumns', 'Table exceeds the column limit.')
    row.push(plainCell(value))
    value = ''
    state = 'start'
  }
  for (let i = 0; i < text.length; i++) {
    const char = text[i]!
    endedRecord = false
    if (state === 'quoted') {
      if (char === '"') {
        if (text[i + 1] === '"') { value += '"'; i++ }
        else state = 'closed'
      } else value += char
    } else if (char === delimiter) finishCell()
    else if (char === '\n' || char === '\r') {
      finishCell()
      appendRow(rows, row, limits)
      row = []
      if (char === '\r' && text[i + 1] === '\n') i++
      endedRecord = true
    } else if (state === 'closed') fail('syntax', 'textAfterQuote', 'Unexpected text after a quoted field.')
    else if (char === '"' && state === 'start') state = 'quoted'
    else {
      if (char === '"' && delimiter === ',') fail('syntax', 'partialQuote', 'Quotes must enclose the whole CSV field.')
      value += char
      state = 'plain'
    }
    // Avoid collecting an oversized cell even before its separator arrives.
    if (value.length > limits.maxCellBytes) fail('limit', 'cellTooLarge', 'A table cell exceeds the size limit.')
  }
  if (state === 'quoted') fail('syntax', 'unterminatedQuote', 'Unterminated quoted field.')
  if (!endedRecord) { finishCell(); appendRow(rows, row, limits) }
  return { rows, header: false }
}

/** Absolute HTTP(S) and mailto links only; no credentials, control/space characters or relative resolution. */
function safeLink(href: string): string {
  if (!/^(https?:\/\/|mailto:)/i.test(href) || Array.from(href).some(char => char.charCodeAt(0) <= 32 || (char.charCodeAt(0) >= 127 && char.charCodeAt(0) <= 159)) || href.includes('\\')) {
    fail('unsafe_url', 'unsafeLink', 'Table contains an unsupported link URL.')
  }
  try {
    const url = new URL(href)
    if (url.username || url.password || (url.protocol !== 'mailto:' && !url.hostname)) {
      fail('unsafe_url', 'unsafeLink', 'Table contains an unsupported link URL.')
    }
  } catch { fail('unsafe_url', 'unsafeLink', 'Table contains an unsupported link URL.') }
  return href
}

function extractCell(cell: Element, limits: TableLimits): RichCell {
  let bytes = 0
  function addBytes(text: string) {
    bytes += byteLength(text)
    if (bytes > limits.maxCellBytes) fail('limit', 'cellTooLarge', 'A table cell exceeds the size limit.')
  }
  function children(parent: Node, depth: number): InlineRun[] {
    if (depth > 64) fail('unsupported', 'nestedFormatting', 'Table formatting is nested too deeply.')
    const result: InlineRun[] = []
    let previousBlock = false
    for (const child of parent.childNodes) {
      if (child.nodeType === 8) continue
      if (child.nodeType === 3) {
        const text = child.textContent ?? ''
        addBytes(text)
        if (text) result.push({ kind: 'text', text })
        previousBlock = false
        continue
      }
      if (child.nodeType !== 1) fail('unsupported', 'unsupportedContent', 'Table contains unsupported content.')
      const element = child as Element
      const tag = element.tagName
      if (ignored.has(tag)) continue
      if (!inline.has(tag)) fail('unsupported', 'unsupportedContent', 'Table contains unsupported content.')
      const block = tag === 'P' || tag === 'DIV'
      if ((block || previousBlock) && result.length && result.at(-1)?.kind !== 'break') {
        addBytes('\n'); result.push({ kind: 'break' })
      }
      if (tag === 'BR') { addBytes('\n'); result.push({ kind: 'break' }) }
      else {
        const href = tag === 'A' ? safeLink(element.getAttribute('href') ?? '') : undefined
        const content = children(child, depth + 1)
        if (content.length) {
          if (tag === 'B' || tag === 'STRONG') result.push({ kind: 'strong', children: content })
          else if (tag === 'I' || tag === 'EM') result.push({ kind: 'emphasis', children: content })
          else if (tag === 'CODE') result.push({ kind: 'code', children: content })
          else if (href !== undefined) result.push({ kind: 'link', href, children: content })
          else result.push(...content)
        }
      }
      previousBlock = block
    }
    return result
  }
  return children(cell, 0)
}

function structuralChildren(parent: Element): Element[] {
  const elements: Element[] = []
  for (const child of parent.childNodes) {
    if (child.nodeType === 8 || (child.nodeType === 3 && !child.textContent?.trim())) continue
    if (child.nodeType !== 1) fail('unsupported', 'unsupportedLayout', 'Table contains unsupported layout.')
    const element = child as Element
    if (!ignored.has(element.tagName)) elements.push(element)
  }
  return elements
}

function parseHtml(html: string, limits: TableLimits): ParsedTable | null {
  // Template contents are inert: never attach pasted nodes to a live document.
  const template = document.createElement('template')
  template.innerHTML = html
  const tables = template.content.querySelectorAll('table')
  if (!tables.length) return null
  if (tables.length !== 1) fail('unsupported', 'multipleTables', 'Nested or multiple tables are unsupported.')
  const table = tables[0]!
  const rowElements: Element[] = []
  for (const child of structuralChildren(table)) {
    if (child.tagName === 'TR') rowElements.push(child)
    else if (['THEAD', 'TBODY', 'TFOOT'].includes(child.tagName)) {
      const sectionRows = structuralChildren(child)
      if (sectionRows.some(row => row.tagName !== 'TR') || (child.tagName === 'THEAD' && (sectionRows.length !== 1 || rowElements.length !== 0))) {
        fail('unsupported', 'unsupportedRowLayout', 'Table contains unsupported header or row layout.')
      }
      if (rowElements.length + sectionRows.length > limits.maxRows) fail('limit', 'tooManyRows', 'Table exceeds the row limit.')
      for (const row of sectionRows) rowElements.push(row)
    } else if (child.tagName === 'COLGROUP') {
      if (structuralChildren(child).some(column => column.tagName !== 'COL')) fail('unsupported', 'unsupportedColumns', 'Table contains unsupported columns.')
    } else fail('unsupported', 'unsupportedLayout', 'Table contains unsupported layout.')
  }
  if (!rowElements.length) fail('empty', 'noRows', 'Clipboard table contains no rows.')
  if (rowElements.length > limits.maxRows) fail('limit', 'tooManyRows', 'Table exceeds the row limit.')
  const rows: RichCell[][] = []
  let header = false
  for (const [index, rowElement] of rowElements.entries()) {
    const cells = structuralChildren(rowElement)
    if (cells.some(cell => !['TD', 'TH'].includes(cell.tagName))) fail('unsupported', 'unsupportedCells', 'Table contains unsupported cells.')
    const headings = cells.filter(cell => cell.tagName === 'TH').length
    if (headings && (index !== 0 || headings !== cells.length)) fail('unsupported', 'headerRow', 'Only a single complete header row is supported.')
    if (index === 0) header = headings > 0 || rowElement.parentElement?.tagName === 'THEAD'
    if (cells.length > limits.maxColumns || (rows.length + 1) * cells.length > limits.maxCells) fail('limit', 'tooManyColumnsOrCells', 'Table exceeds the column or cell limit.')
    const row: RichCell[] = []
    for (const cell of cells) {
      for (const attribute of ['rowspan', 'colspan']) {
        if (cell.hasAttribute(attribute) && cell.getAttribute(attribute) !== '1') fail('unsupported', 'mergedCells', 'Merged cells are unsupported.')
      }
      row.push(extractCell(cell, limits))
    }
    appendRow(rows, row, limits)
  }
  return { rows, header }
}

/** Prefer a single HTML table; use text only when HTML has no table. Reject errors without fallback/truncation. */
export function parseClipboardTable(input: { html?: string; text: string }, limits: TableLimits): ParsedTable | TableInputError {
  try {
    const bounded = { ...TABLE_LIMITS }
    for (const key of Object.keys(TABLE_LIMITS) as (keyof TableLimits)[]) {
      if (!Number.isSafeInteger(limits[key]) || limits[key] < 1) fail('limit', 'invalidLimits', 'Invalid table limits.')
      bounded[key] = Math.min(limits[key], TABLE_LIMITS[key])
    }
    if (input.html) {
      checkInput(input.html, bounded)
      const table = parseHtml(input.html, bounded)
      if (table) return table
    }
    checkInput(input.text, bounded)
    return parseDelimited(input.text, bounded)
  } catch (error) {
    if (typeof error === 'object' && error !== null && 'kind' in error && error.kind === 'error') return error as TableInputError
    return { kind: 'error', code: 'syntax', reason: 'unparsable', message: 'Clipboard table could not be parsed.' }
  }
}
