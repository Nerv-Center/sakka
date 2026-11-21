import { TABLE_LIMITS, type InlineRun, type ParsedTable, type RichCell } from './clipboard'
import { encodeLiteral, lastScalar, wordy, type LiteralContext } from './projection'
import type { InlineMark, InlineNode } from './types'

export type EncodedCell = { raw: string; text: string; children: InlineNode[] }
export type EncodedTable = { rows: EncodedCell[][]; header: boolean }
const bytes = (text: string) => new TextEncoder().encode(text).length
class InvalidTable extends Error { constructor(readonly code: 'unsupported_edit' | 'limit') { super(code) } }
const fail = (code: 'unsupported_edit' | 'limit' = 'unsupported_edit'): never => { throw new InvalidTable(code) }

/** Validate the bounded rich-data contract again at the mutation boundary. */
export function encodeTableInput(input: ParsedTable): EncodedTable | { code: 'unsupported_edit' | 'limit' } {
  try {
    const rows = input?.rows, columns = rows?.[0]?.length
    if (!Array.isArray(rows) || !columns || typeof input.header !== 'boolean') fail()
    if (rows.length > TABLE_LIMITS.maxRows || columns! > TABLE_LIMITS.maxColumns || rows.length * columns! > TABLE_LIMITS.maxCells) fail('limit')
    let total = 0, nodes = 0, complexEntries = 0
    const encoded = rows.map(row => {
      if (!Array.isArray(row) || row.length !== columns) fail()
      return row.map(cell => {
        const result = encodeCell(cell, () => { if (++nodes > 65536) fail('limit') })
        const compact = result.children.length === 1 && result.children[0]?.kind === 'text' && result.children[0].marks.length === 0 && result.raw === result.text
        if (!compact) complexEntries += result.children.reduce((sum, child) => sum + 1 + (child.kind === 'text' ? child.maps.length + child.marks.length : 0), 0)
        if (complexEntries > 16384) fail('limit')
        total += bytes(result.text)
        if (total > TABLE_LIMITS.maxInputBytes) fail('limit')
        return result
      })
    })
    return { rows: encoded, header: input.header }
  } catch (error) {
    if (error instanceof InvalidTable) return { code: error.code }
    throw error
  }
}

function encodeCell(cell: RichCell, charge: () => void): EncodedCell {
  // A cell's content block starts a line right after its `[`.
  const result = encodeInline(cell, { before: '[', after: ']', lineStart: true }, [], { charge, maxBytes: TABLE_LIMITS.maxCellBytes })
  if ('code' in result) fail(result.code)
  const encoded = result as EncodedCell
  if (!encoded.children.length) encoded.children.push({ kind: 'text', text: '', range: { from: 0, to: 0 }, maps: [{ kind: 'identity', range: { from: 0, to: 0 }, display: { from: 0, to: 0 } }], marks: [] })
  return encoded
}

/** What one encoding may spend: `charge` runs once per input node and throws past its limit; `maxBytes` bounds the display text. */
export type InlineBudget = { charge(): void; maxBytes: number }
function defaultBudget(): InlineBudget {
  let nodes = 0
  return { charge() { if (++nodes > 65536) fail('limit') }, maxBytes: TABLE_LIMITS.maxInputBytes }
}

/**
 * Encode rich inline runs as Typst markup with exact maps from offset 0. `context` is the raw
 * source around the result; each piece is encoded against its own neighbours. Marks in
 * `openMarks` are already open where the result goes: a nested mark of the same kind is
 * dropped and its children kept, and an open code mark makes all text raw code. Typst reads a
 * `*` or `_` between two word characters as text, so a strong or emphasis run whose opener or
 * closer would land there is written without its delimiters and its children stay unmarked.
 */
export function encodeInline(runs: InlineRun[], context: LiteralContext, openMarks: InlineMark['kind'][], budget: InlineBudget = defaultBudget()): EncodedCell | { code: 'unsupported_edit' | 'limit' } {
  try {
    const plain = new Set<InlineRun>()
    let result = encodeRuns(runs, context, openMarks, budget, plain)
    // Dropping delimiters joins their neighbours, which can put another delimiter inside a word;
    // each pass drops at least one run. Every input node was charged on the first pass.
    const charged: InlineBudget = { charge() {}, maxBytes: budget.maxBytes }
    for (;;) {
      const inWord = result.spans.filter(span => wordDelimiter(result.cell.raw, span, context))
      if (!inWord.length) return result.cell
      for (const span of inWord) for (const run of span.runs) plain.add(run)
      result = encodeRuns(runs, context, openMarks, charged, plain)
    }
  } catch (error) {
    if (error instanceof InvalidTable) return { code: error.code }
    throw error
  }
}

/** Whether a strong or emphasis span's opener or closer has a word character directly on both sides. */
function wordDelimiter(raw: string, span: Span, context: LiteralContext): boolean {
  // Both delimiters are one UTF-16 unit, so their neighbours are found by string index.
  const before = (at: number) => at ? lastScalar(raw.slice(Math.max(0, at - 2), at)) : lastScalar(context.before)
  const after = (at: number) => { const value = at < raw.length ? raw : context.after, index = at < raw.length ? at : 0; return index < value.length ? String.fromCodePoint(value.codePointAt(index)!) : '' }
  const inWord = (at: number) => wordy(before(at)) && wordy(after(at + 1))
  return inWord(span.opener) || inWord(span.closer)
}

/** A strong or emphasis span with the string indices of its opener and closer in the raw result. */
type Span = { runs: InlineRun[]; opener: number; closer: number }
function encodeRuns(input: InlineRun[], context: LiteralContext, openMarks: InlineMark['kind'][], budget: InlineBudget, plain: ReadonlySet<InlineRun>): { cell: EncodedCell; spans: Span[] } {
  const spans: Span[] = []
  let text = '', offset = 0, displayBytes = 0
  const raw = rawWriter()
  const children: InlineNode[] = [], openCode = openMarks.includes('code')
  const inCode = (marks: InlineMark[]) => openCode || marks.some(mark => mark.kind === 'code')
  // A piece waits until the source after it is known: the next delimiter, break or the source after the result.
  let pending: { text: string; marks: InlineMark[] } | undefined
  function append(value: string) { flush(value); raw.write(value); offset += bytes(value) }
  function flush(next: string) {
    if (!pending) return
    const { text: piece, marks } = pending
    pending = undefined
    // A piece starts a line where the context does, or right after a link's `[`, which opens a content block.
    const lineStart = raw.length ? raw.afterBracket : context.lineStart
    const encoded = encodeLiteral(piece, { before: (context.before + raw.tail).slice(-32), after: next, lineStart }, inCode(marks))
    if (!encoded) fail()
    const from = offset
    raw.write(encoded!.raw); offset += bytes(encoded!.raw); text += piece
    const previous = children.at(-1)
    const adjacent = previous?.kind === 'text' && previous.range.to === from && previous.marks.length === marks.length && previous.marks.every((mark, index) => mark === marks[index])
    const display = adjacent ? previous.text.length : 0
    const maps = encoded!.maps.map(map => ({ ...map, range: { from: from + map.range.from, to: from + map.range.to }, display: { from: display + map.display.from, to: display + map.display.to } }))
    if (adjacent) { previous.text += piece; previous.range.to = offset; previous.maps.push(...maps) }
    else children.push({ kind: 'text', range: { from, to: offset }, text: piece, marks: [...marks], maps })
  }
  function count(value: string) {
    if (value.length > budget.maxBytes) fail('limit')
    displayBytes += bytes(value)
    if (displayBytes > budget.maxBytes) fail('limit')
  }
  function linebreak() {
    count('\n'); flush('#'); const from = offset; append('#linebreak()'); text += '\n'
    children.push({ kind: 'break', range: { from, to: offset } })
  }
  function literal(value: string, marks: InlineMark[]) {
    if (typeof value !== 'string') fail()
    count(value)
    // Newline sequences have one forced-break display position, never source structure.
    const pieces = value.split(/(\r\n|\r|\n)/)
    for (let i = 0; i < pieces.length; i++) {
      const piece = pieces[i]!
      // Raw code has no line breaks: `#linebreak()` there would be shown as text.
      if (i % 2) { if (inCode(marks)) fail(); displayBytes--; linebreak(); continue }
      if (!piece) continue
      if (pending) pending.text += piece
      else pending = { text: piece, marks }
    }
  }
  function visit(runs: InlineRun[], marks: InlineMark[], depth: number) {
    if (!Array.isArray(runs) || depth > 32) fail()
    for (let index = 0; index < runs.length; index++) {
      const run = runs[index]!
      budget.charge()
      if (!run || typeof run !== 'object') fail()
      if (run.kind === 'text') { literal(run.text, marks); continue }
      if (run.kind === 'break') { if (inCode(marks)) fail(); linebreak(); continue }
      if (!['strong', 'emphasis', 'code', 'link'].includes(run.kind)) fail()
      if (openMarks.includes(run.kind) || plain.has(run)) { visit(run.children, marks, depth + 1); continue }
      if (openCode || marks.some(mark => mark.kind === run.kind || mark.kind === 'code')) fail()
      if (run.kind === 'link' && !safeLink(run.href)) fail()
      const opening = run.kind === 'strong' ? '*' : run.kind === 'emphasis' ? '_' : run.kind === 'code' ? '`' : `#link(${JSON.stringify((run as Extract<InlineRun, { kind: 'link' }>).href)})[`
      const closing = run.kind === 'link' ? ']' : opening
      flush(opening); const from = offset, opener = raw.length; append(opening)
      const mark: InlineMark = { kind: run.kind as InlineMark['kind'], range: { from, to: 0 }, contentRange: { from: offset, to: 0 }, ...(run.kind === 'link' ? { href: run.href } : {}) }
      const nestedMarks = [...marks, mark]
      let span = run as Exclude<InlineRun, { kind: 'text' | 'break' }>
      const shared: InlineRun[] = []
      // Equal adjacent pasted spans share one delimiter pair, including code spans.
      // Visiting their children in place preserves the input-node and depth budgets.
      for (;;) {
        if (span.kind === 'code' && (!Array.isArray(span.children) || span.children.some(child => child.kind !== 'text' || /[`\r\n]/.test(child.text)))) fail()
        shared.push(span)
        visit(span.children, nestedMarks, depth + 1)
        const next = runs[index + 1]
        if (!next || plain.has(next) || next.kind !== run.kind || next.kind === 'link' && (run.kind !== 'link' || next.href !== run.href)) break
        budget.charge(); index++; span = next as Exclude<InlineRun, { kind: 'text' | 'break' }>
      }
      flush(closing)
      if (offset === mark.contentRange.from) fail()
      const closer = raw.length
      mark.contentRange.to = offset; append(closing); mark.range.to = offset
      if (run.kind === 'strong' || run.kind === 'emphasis') spans.push({ runs: shared, opener, closer })
    }
  }
  visit(input, [], 0)
  flush(context.after)
  return { cell: { raw: raw.join(), text, children }, spans }
}
/**
 * The raw result, written in pieces. Joining the string once at the end and keeping only its end
 * for the lookbehind keeps each write from copying everything written before it.
 */
function rawWriter() {
  const parts: string[] = []
  const writer = {
    length: 0,
    /** The last 64 UTF-16 units written. */
    tail: '',
    /** Whether the result ends with `[` and then only spaces or tabs: a link's content block, where a line starts. */
    afterBracket: false,
    write(value: string) {
      parts.push(value)
      writer.length += value.length
      writer.tail = (writer.tail + value.slice(-64)).slice(-64)
      let at = value.length
      while (at && (value[at - 1] === ' ' || value[at - 1] === '\t')) at--
      if (at) writer.afterBracket = value[at - 1] === '['
    },
    join: () => parts.join(''),
  }
  return writer
}
function safeLink(value: string): boolean {
  if (typeof value !== 'string' || value.length > 16384 || !/^(https?:\/\/|mailto:)/i.test(value) || [...value].some(char => char.trim() === '' || char === '\\' || char.charCodeAt(0) < 32 || char.charCodeAt(0) >= 127 && char.charCodeAt(0) <= 159)) return false
  try { const url = new URL(value); return !url.username && !url.password && (url.protocol === 'mailto:' ? !!url.pathname : !!url.hostname) } catch { return false }
}
