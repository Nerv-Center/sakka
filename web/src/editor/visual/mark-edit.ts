import { capabilities, displayText, guardEnumMarker, inWord, inlineNodes, joinContiguous, jointByte, lineStartBytes, rawToDisplay, verifyRun } from './projection'
import { moveProjectionOffsets } from './projection-offsets'
import { escapeAt, isMark, isTextNode, joinRuns, shiftNode, sliceRun, type RangePlan } from './range-edit'
import { editMapper, flattenTables } from './table-projection'
import { MAX_BODY_BYTES } from './source-session'
import type { EditRejected, RawSelection, SourceSnapshot } from './document-types'
import type { ByteRange, EditableNode, InlineMark, InlineNode, LiteralRun, Projection, ProjectionNode, RawEdit } from './types'

const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true }), lenient = new TextDecoder()
const size = (text: string) => encoder.encode(text).length
const point = (at: number): ByteRange => ({ from: at, to: at })
const blank = (byte: number | undefined) => byte === 32 || byte === 9 || byte === 10 || byte === 13
const delimiters = { strong: '*', emphasis: '_' } as const

/**
 * Bold or italic over raw bytes [from, to) of the base revision, which may cross runs and
 * blocks. `toggle` removes the mark when all of the selected text has it and adds it otherwise.
 */
export type MarkEdit = { from: number; to: number; mark: 'strong' | 'emphasis'; action: 'add' | 'remove' | 'toggle'; selection: RawSelection; historyGroup: string }

/** A selected part of one literal run: display range [start, end), undefined off a boundary. */
type Segment = { node: EditableNode; run: LiteralRun; start?: number; end?: number }
function segments(nodes: ProjectionNode[], from: number, to: number): Segment[] {
  return nodes.filter(isTextNode).flatMap(node => inlineNodes(node).flatMap(run => {
    if (run.kind !== 'text' || !run.text || run.range.to <= from || run.range.from >= to) return []
    return [{ node, run, start: from <= run.range.from ? 0 : rawToDisplay(run, from), end: to >= run.range.to ? run.text.length : rawToDisplay(run, to) }]
  }))
}

/** Whether the selected text has the mark everywhere, somewhere or nowhere. Spaces alone count as neither. */
export function markState(projection: Projection, from: number, to: number, mark: 'strong' | 'emphasis'): 'all' | 'some' | 'none' {
  let marked = 0, plain = 0
  for (const { run, start, end } of segments(flattenTables(projection).projection.nodes, from, to)) {
    if (!run.text.slice(start ?? 0, end ?? run.text.length).trim()) continue
    if (run.marks.some(value => value.kind === mark)) marked++
    else plain++
  }
  return marked && !plain ? 'all' : marked ? 'some' : 'none'
}

/**
 * A delimiter in a block's sequence: one of the parser's (`range` its source bytes) or a new
 * one (`range` empty, at the byte it is written before). A closer's `pair` is its opener.
 */
type Token = { kind: 'token'; open: boolean; mark: InlineMark['kind']; text: string; range: ByteRange; added: boolean; source?: InlineMark; href?: string; pair?: Token; at?: number }
type Piece = { kind: 'piece'; run: LiteralRun; selected: boolean }
type Other = { kind: 'other'; node: InlineNode }
type Item = Token | Piece | Other
type Block = { node: EditableNode; items: Item[]; deleted: Token[] }

/**
 * Plan bold or italic over a selection. Adding wraps each selected part of a literal run that
 * lacks the mark, per block; removing closes the mark before the selection and reopens it
 * after. A closer directly followed by an opener of the same kind is then cancelled and an
 * empty pair dropped. Refused: delimiters Typst would read as text inside a word, selected
 * code, comments touching the selection and blocks whose structure was built locally.
 */
export function planMarkEdit(projection: Projection, edit: MarkEdit, snapshot: SourceSnapshot): RangePlan | EditRejected {
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (projection.revision !== snapshot.revision) return reject('stale_revision')
  if (projection.mode !== 'visual') return reject('unsupported_edit')
  const raw = encoder.encode(snapshot.document.body)
  if (raw.length !== projection.byteLength) return reject('source_mismatch')
  const { from, to, mark } = edit
  if (![from, to].every(at => Number.isSafeInteger(at) && at >= 0 && at <= raw.length) || from > to) return reject('invalid_boundary')
  if (from === to) return reject('unsupported_edit')
  const add = edit.action === 'add' || edit.action === 'toggle' && markState(projection, from, to, mark) !== 'all'
  const flat = flattenTables(projection), nodes = flat.projection.nodes
  const source = (range: ByteRange) => decoder.decode(raw.subarray(range.from, range.to))
  const selected = segments(nodes, from, to)
  const owners = [...new Set(selected.map(segment => segment.node))]
  if (!owners.length) return reject('unsupported_edit')
  if (owners.some(node => node.structuralRevision !== undefined && node.structuralRevision !== projection.revision)) return reject('stale_revision')
  for (const node of owners) {
    if (!capabilities(node).includes('inlineMark') || node.trivia?.some(trivia => trivia.from <= to && trivia.to >= from)) return reject('unsupported_edit')
    if (inlineNodes(node).some(run => run.kind === 'text' && !verifyRun(run, raw))) return reject('source_mismatch')
  }
  if (selected.some(({ start, end }) => start === undefined || end === undefined)) return reject('invalid_boundary')
  if (selected.some(({ run }) => run.marks.some(value => value.kind === 'code'))) return reject('unsupported_edit')

  const blocks: Block[] = []
  for (const node of owners) {
    const items = sequence(node, from, to, source)
    if (!items) return reject('unsupported_edit')
    const block: Block = { node, items, deleted: [] }
    if (!(add ? wrap(block, mark) : unwrap(block, mark))) return reject('unsupported_edit')
    normalize(block)
    if (!nested(block.items)) return reject('unsupported_edit')
    blocks.push(block)
  }

  // The delimiter edits, in source order; each new delimiter learns its byte in the edited body.
  const changes: { edit: RawEdit; token: Token }[] = []
  for (const block of blocks) {
    for (const token of block.deleted) changes.push({ edit: { range: { ...token.range }, expected: token.text, insert: '' }, token })
    for (const item of block.items) if (item.kind === 'token' && item.added) changes.push({ edit: { range: { ...item.range }, expected: '', insert: item.text }, token: item })
  }
  if (!changes.length) return reject('unsupported_edit')
  const order = new Map(blocks.flatMap(block => block.items).map((item, index) => [item, index]))
  changes.sort((a, b) => a.edit.range.from - b.edit.range.from || a.edit.range.to - b.edit.range.to || (order.get(a.token) ?? 0) - (order.get(b.token) ?? 0))
  let delta = 0
  for (const { edit, token } of changes) {
    if (token.added) token.at = edit.range.from + delta
    delta += size(edit.insert) - edit.range.to + edit.range.from
  }
  const marked = changes.map(change => change.edit), map = editMapper(marked)
  const written = applyEdits(raw, marked)
  // `*` and `_` between two word characters are text to Typst, not delimiters.
  for (const block of blocks) {
    for (const item of block.items) {
      if (item.kind !== 'token' || !(item.mark === 'strong' || item.mark === 'emphasis') || item.text !== delimiters[item.mark]) continue
      const at = item.added ? item.at! : map.point(item.range.from, 1)
      if (inWord(written, at, at + 1)) return reject('unsupported_edit')
    }
  }

  // Retained identity-spelled ASCII punctuation (quotes aside) next to a delimiter is escaped
  // where it could change meaning. A removed delimiter joins its neighbours, so punctuation on
  // both sides is escaped, brackets included (`-` reaching a line start, `-` and `-` making `--`,
  // `[` after a link's `]` becoming a second argument); the pair rule below escapes a bracket's
  // partner. Next to a written delimiter every mark is escaped (`*/`, `<_` starting a label,
  // `@_` a reference) except sentence punctuation, and brackets, which the pair rule handles.
  // A `-` right after a written delimiter is escaped too when a numeric character follows it.
  // Raw code text has no escapes.
  const escapes = new Set<number>(), sentencePunctuation = ',.;:!?()-[]'
  for (const block of blocks) {
    const gone = block.deleted.map(token => token.range)
    const inside = (at: number) => gone.find(range => range.from <= at && at < range.to)
    const left = (at: number) => { for (let range = inside(at); range; range = inside(at)) at = range.from - 1; return at }
    const right = (at: number) => { for (let range = inside(at); range; range = inside(at)) at = range.to; return at }
    const changed = [...block.items.filter((item): item is Token => item.kind === 'token' && item.added), ...block.deleted]
    const code = (at: number) => block.items.some(item => item.kind === 'piece' && item.run.range.from <= at && at < item.run.range.to && item.run.marks.some(value => value.kind === 'code'))
    for (const token of changed) {
      const before = left(token.range.from - 1), after = right(token.range.to), written = token.added
      // Only a break child is accepted beside a delimiter (any other embedded child takes away the
      // block's mark capability), and a delimiter right after its `\` would be escaped by it.
      const owner = block.items.find((item): item is Other => item.kind === 'other' && item.node.range.from <= before && before < item.node.range.to)
      if (owner && (owner.node.kind !== 'break' || raw[before] === 92)) return reject('unsupported_edit')
      // Typst skips blanks at a line start: a removed opener must not leave one there.
      if (!written && blank(raw[after]) && lineStartBytes(raw, before + 1, block.node)) return reject('unsupported_edit')
      for (const at of [before, after]) {
        if (!jointByte(raw, block.node, at) || code(at)) continue
        const byte = raw[at]!
        // A token starting with `-` and a numeric character is the minus shorthand.
        const minus = at === after && byte === 45 && /^\p{N}/u.test(lenient.decode(raw.subarray(at + 1, at + 5)))
        if (!written || minus || !sentencePunctuation.includes(String.fromCharCode(byte))) escapes.add(at)
      }
    }
  }
  // A literal `[` and `]` pair counts as nesting in Typst markup, and a `]` ends a bold or italic
  // span early. A pair that a span now separates, or whose other bracket is escaped, is escaped
  // whole; a bracket with no partner inside a new or changed span is refused.
  for (const block of blocks) {
    const closers = new Map(block.items.flatMap(item => item.kind === 'token' && !item.open ? [[item.pair!, item] as const] : []))
    const changedSpan = (opener: Token) => { const closer = closers.get(opener); return opener.added || !closer || closer.added || closer.source !== opener.source }
    const brackets: { at: number; open: boolean; spans: Token[] }[] = [], stack: Token[] = []
    for (const item of block.items) {
      if (item.kind === 'token') { if (item.open) stack.push(item); else stack.pop(); continue }
      if (item.kind !== 'piece' || item.run.marks.some(value => value.kind === 'code')) continue
      for (const map of item.run.maps) {
        if (map.kind !== 'identity') continue
        for (let at = map.range.from; at < map.range.to; at++) if (raw[at] === 91 || raw[at] === 93) brackets.push({ at, open: raw[at] === 91, spans: [...stack] })
      }
    }
    const open: typeof brackets = [], lone: typeof brackets = []
    for (const bracket of brackets) {
      if (bracket.open) { open.push(bracket); continue }
      const partner = open.pop()
      if (!partner) { lone.push(bracket); continue }
      const split = partner.spans.length !== bracket.spans.length || partner.spans.some((span, index) => span !== bracket.spans[index])
      if (split || escapes.has(partner.at) !== escapes.has(bracket.at)) { escapes.add(partner.at); escapes.add(bracket.at) }
    }
    // Typst also pairs brackets across paragraphs, so an escaped bracket whose partner is not in
    // this block would leave that partner unmatched.
    if ([...lone, ...open].some(bracket => escapes.has(bracket.at) || bracket.spans.some(changedSpan))) return reject('unsupported_edit')
  }
  const respelled = [...escapes].map(at => ({ range: { from: at, to: at + 1 }, expected: String.fromCharCode(raw[at]!), insert: '\\' + String.fromCharCode(raw[at]!) }))
  let edits = joinContiguous(raw, [...marked, ...respelled].sort((a, b) => a.range.from - b.range.from || a.range.to - b.range.to))
  // A removed opener can leave digits and a period at a line start, which Typst reads as an enum marker.
  const periods: number[] = []
  for (const block of blocks) {
    for (let guarded = guardEnumMarker(raw, edits, block.node); guarded.period !== undefined; guarded = guardEnumMarker(raw, edits, block.node)) {
      periods.push(guarded.period); edits = joinContiguous(raw, guarded.edits)
    }
  }
  const grown = edits.reduce((sum, item) => sum + size(item.insert) - item.range.to + item.range.from, 0)
  if (raw.length + grown > MAX_BODY_BYTES) return reject('limit')

  // The local result: rebuilt blocks in the delimiter edits' coordinates, then each escape applied.
  const rebuilt = new Map(blocks.map(block => [block.node, rebuild(block, map, projection.revision)]))
  let local: ProjectionNode[] | undefined = nodes.map(node => node.kind === 'editable' && rebuilt.has(node) ? rebuilt.get(node)! : shiftNode(node, map.point(node.range.from, 1) - node.range.from, map))
  const phase = [...escapes].map(at => map.point(at, 1)).sort((a, b) => b - a)
  for (const at of phase) local = local && escapeAt(local, at, 1, 2)
  for (const at of periods) local = local && escapeAt(local, at, 1, 2)
  const restored = local && flat.restore({ ...flat.projection, nodes: local }, edits)
  if (!restored) return reject('unsupported_edit')

  // The selection keeps the same text: inside new delimiters, before the backslash of an escape at its start.
  const shifted = (at: number) => {
    let result = at + phase.filter(value => value < at).length
    for (const period of periods) if (period < result) result++
    return result
  }
  const start = shifted(map.point(from, 1)), end = shifted(map.point(to, -1))
  const forward = edit.selection.anchor <= edit.selection.head
  const final = editMapper(edits)
  return {
    transaction: { baseRevision: snapshot.revision, origin: 'visual', edits, selection: edit.selection,
      selectionAfter: { anchor: forward ? start : end, head: forward ? end : start, affinity: 'after' }, historyGroup: edit.historyGroup },
    projection: { ...projection, revision: projection.revision + 1, byteLength: raw.length + grown, nodes: restored.nodes,
      ...moveProjectionOffsets(projection, final.point),
      diagnostics: projection.diagnostics.map(diagnostic => ({ ...diagnostic, range: final.range(diagnostic.range) })) },
  }
}

/**
 * A block's children in source order with each mark's opener and closer as tokens and the runs
 * split at the selection. A break or embedded child stays inside the marks whose content holds
 * it. Undefined when the parts are not in source order.
 */
function sequence(node: EditableNode, from: number, to: number, source: (range: ByteRange) => string): Item[] | undefined {
  const items: Item[] = [], open: Token[] = []
  const close = (depth: number) => {
    while (open.length > depth) {
      const opener = open.pop()!, mark = opener.source!, range = { from: mark.contentRange.to, to: mark.range.to }
      items.push({ kind: 'token', open: false, mark: mark.kind, text: source(range), range, added: false, source: mark, pair: opener })
    }
  }
  for (const child of inlineNodes(node)) {
    if (child.kind !== 'text') {
      let depth = 0
      while (depth < open.length && open[depth]!.source!.contentRange.from <= child.range.from && child.range.to <= open[depth]!.source!.contentRange.to) depth++
      close(depth); items.push({ kind: 'other', node: child }); continue
    }
    if (!child.text) continue
    let common = 0
    while (common < open.length && common < child.marks.length && isMark(open[common]!.source!, child.marks[common]!)) common++
    close(common)
    for (const mark of child.marks.slice(common)) {
      const range = { from: mark.range.from, to: mark.contentRange.from }
      const token: Token = { kind: 'token', open: true, mark: mark.kind, text: source(range), range, added: false, source: mark, ...(mark.href ? { href: mark.href } : {}) }
      items.push(token); open.push(token)
    }
    const start = from <= child.range.from ? 0 : rawToDisplay(child, Math.min(from, child.range.to))!
    const end = to >= child.range.to ? child.text.length : rawToDisplay(child, Math.max(to, child.range.from))!
    const parts: [number, number, boolean][] = [[0, start, false], [start, Math.max(start, end), true], [Math.max(start, end), child.text.length, false]]
    for (const [begin, finish, selected] of parts) if (begin < finish) items.push({ kind: 'piece', run: sliceRun(child, begin, finish), selected })
  }
  close(0)
  const range = (item: Item) => item.kind === 'token' ? item.range : item.kind === 'piece' ? item.run.range : item.node.range
  return items.every((item, index) => index === 0 || range(items[index - 1]!).to <= range(item).from) ? items : undefined
}

/** Wrap each selected piece that lacks the mark in a new pair of delimiters. */
function wrap(block: Block, mark: 'strong' | 'emphasis'): boolean {
  for (let index = 0; index < block.items.length; index++) {
    let item = block.items[index]!
    if (item.kind !== 'piece' || !item.selected || item.run.marks.some(value => value.kind === mark)) continue
    // After a forced line break the opener goes after the blanks that follow it, never right after its `\`.
    const previous = block.items[index - 1]
    if (previous?.kind === 'other' && previous.node.kind === 'break') {
      const blanks = /^\s*/.exec(item.run.text)![0].length
      if (blanks === item.run.text.length) continue
      if (blanks) {
        const rest: Piece = { kind: 'piece', run: sliceRun(item.run, blanks, item.run.text.length), selected: true }
        block.items.splice(index, 1, { kind: 'piece', run: sliceRun(item.run, 0, blanks), selected: true }, rest)
        item = rest; index++
      }
    }
    const opener: Token = { kind: 'token', open: true, mark, text: delimiters[mark], range: point(item.run.range.from), added: true }
    const closer: Token = { kind: 'token', open: false, mark, text: delimiters[mark], range: point(item.run.range.to), added: true, pair: opener }
    block.items.splice(index, 1, opener, item, closer); index += 2
  }
  return true
}
/**
 * End each mark of the kind before the first selected piece it holds and reopen it after the
 * last, where it is the innermost open mark. False for a mark not written with its delimiters.
 */
function unwrap(block: Block, mark: 'strong' | 'emphasis'): boolean {
  const items = block.items
  const holds = (item: Item, value: InlineMark) => item.kind === 'piece' && item.selected && item.run.marks.some(own => isMark(own, value))
  const marks = items.flatMap(item => item.kind === 'piece' && item.selected ? item.run.marks.filter(value => value.kind === mark) : [])
    .filter((value, index, all) => all.findIndex(other => isMark(other, value)) === index)
  for (const value of marks) {
    const opener = items.find((item): item is Token => item.kind === 'token' && item.open && item.source === value)
    const closer = items.find((item): item is Token => item.kind === 'token' && !item.open && item.source === value)
    if (!opener || !closer || opener.text !== delimiters[mark] || closer.text !== delimiters[mark]) return false
    let first = items.findIndex(item => holds(item, value))
    while (first - 1 > items.indexOf(opener) && isOpener(items[first - 1]!)) first--
    const before = items[first]!
    const end: Token = { kind: 'token', open: false, mark, text: delimiters[mark], range: point(start(before)), added: true, pair: opener }
    items.splice(first, 0, end)
    let last = items.length
    while (last > 0 && !holds(items[last - 1]!, value)) last--
    while (last < items.indexOf(closer) && isCloser(items[last]!)) last++
    const reopen: Token = { kind: 'token', open: true, mark, text: delimiters[mark], range: point(finish(items[last - 1]!)), added: true }
    items.splice(last, 0, reopen)
    closer.pair = reopen
  }
  return true
}
const isOpener = (item: Item) => item.kind === 'token' && item.open
const isCloser = (item: Item) => item.kind === 'token' && !item.open
const start = (item: Item) => item.kind === 'token' ? item.range.from : item.kind === 'piece' ? item.run.range.from : item.node.range.from
const finish = (item: Item) => item.kind === 'token' ? item.range.to : item.kind === 'piece' ? item.run.range.to : item.node.range.to

/**
 * Cancel a closer directly followed by an opener of the same kind, so the mark continues, and
 * drop an opener directly followed by its own closer. Only pairs holding a new delimiter change.
 */
function normalize(block: Block): void {
  const items = block.items
  const plain = (token: Token) => (token.mark === 'strong' || token.mark === 'emphasis') && token.text === delimiters[token.mark]
  const drop = (index: number) => { for (const token of items.splice(index, 2) as Token[]) if (!token.added) block.deleted.push(token) }
  for (let index = 0; index + 1 < items.length;) {
    const a = items[index]!, b = items[index + 1]!
    const adjacent = a.kind === 'token' && b.kind === 'token' && a.mark === b.mark && (a.added || b.added) && plain(a) && plain(b) && a.range.to === b.range.from
    if (adjacent && !a.open && b.open) {
      const later = items.find((item): item is Token => item.kind === 'token' && !item.open && item.pair === b)
      if (later) later.pair = a.pair
      drop(index); index = Math.max(0, index - 1)
    } else if (adjacent && a.open && !b.open && b.pair === a) { drop(index); index = Math.max(0, index - 1) }
    else index++
  }
}
/** Whether every closer ends the innermost open mark and every mark ends. */
function nested(items: Item[]): boolean {
  const open: Token[] = []
  for (const item of items) {
    if (item.kind !== 'token') continue
    if (item.open) open.push(item)
    else if (open.pop() !== item.pair) return false
  }
  return !open.length
}

/** The block after the delimiter edits: runs carry the marks open around them, written where their delimiters now are. */
function rebuild(block: Block, map: ReturnType<typeof editMapper>, revision: number): EditableNode {
  const node = block.node
  const at = (token: Token): ByteRange => token.added ? { from: token.at!, to: token.at! + size(token.text) } : map.range(token.range)
  const closers = new Map(block.items.flatMap(item => item.kind === 'token' && !item.open ? [[item.pair!, item] as const] : []))
  const marks = new Map<Token, InlineMark>()
  const markOf = (opener: Token): InlineMark => {
    let value = marks.get(opener)
    if (!value) {
      const begin = at(opener), end = at(closers.get(opener)!)
      value = { kind: opener.mark, range: { from: begin.from, to: end.to }, contentRange: { from: begin.to, to: end.from }, ...(opener.href ? { href: opener.href } : {}) }
      marks.set(opener, value)
    }
    return value
  }
  const open: Token[] = [], children: InlineNode[] = []
  for (const item of block.items) {
    if (item.kind === 'token') { if (item.open) open.push(item); else open.pop() }
    else if (item.kind === 'other') children.push(map.inline(item.node))
    else children.push({ ...item.run, range: map.range(item.run.range), maps: item.run.maps.map(value => ({ ...value, range: map.range(value.range) })), marks: open.map(markOf) })
  }
  const merged = joinRuns(children)
  const result: EditableNode = { ...node, range: { from: map.point(node.range.from, -1), to: map.point(node.range.to, 1) }, text: displayText(merged), children: merged, structuralRevision: revision }
  if (node.contentRange) result.contentRange = { from: map.point(node.contentRange.from, -1), to: map.point(node.contentRange.to, 1) }
  if (node.prefixRange) result.prefixRange = map.range(node.prefixRange)
  if (node.trivia) result.trivia = node.trivia.map(value => map.range(value))
  return result
}
/** The source bytes after sorted, non-overlapping edits. */
function applyEdits(raw: Uint8Array, edits: RawEdit[]): Uint8Array {
  const parts: Uint8Array[] = []
  let at = 0
  for (const edit of edits) { parts.push(raw.subarray(at, edit.range.from), encoder.encode(edit.insert)); at = edit.range.to }
  parts.push(raw.subarray(at))
  const result = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0))
  let offset = 0
  for (const part of parts) { result.set(part, offset); offset += part.length }
  return result
}
