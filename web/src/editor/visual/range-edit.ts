import { compactMaps, displayText, encodeLiteral, guardEnumMarker, inlineNodes, joinContiguous, joinEdits, jointByte, lastScalar, lineStartBytes, literalContext, markerInWord, rawToDisplay, releasedSpaceBefore, sliceMaps, verifyRun } from './projection'
import { gluesMarker } from './marker-guard'
import { moveMedia, moveProjectionOffsets } from './projection-offsets'
import { closeTransaction, intoOpened, openingAt, selectionIntoOpened } from './paragraph-opening'
import { MAX_BODY_BYTES } from './source-session'
import { encodeInline, type EncodedCell } from './table-content'
import { editMapper, isTable, mapTableNode, offsetInline } from './table-projection'
import type { InlineRun } from './clipboard'
import type { DocumentTransaction, EditRejected, RawSelection, SourceSnapshot } from './document-types'
import type { ByteRange, EditableNode, InlineMark, InlineNode, LiteralMap, LiteralRun, Projection, ProjectionNode, RawEdit } from './types'

const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true })
const size = (text: string) => encoder.encode(text).length
const same = (a: ByteRange, b: ByteRange) => a.from === b.from && a.to === b.to
const point = (at: number): ByteRange => ({ from: at, to: at })
const blank = (byte: number | undefined) => byte === 32 || byte === 9 || byte === 10 || byte === 13

/**
 * Replace raw bytes [from, to) of the base revision with rich inline content. An end at a text
 * block's outer edge counts as that block's content edge. The parser merges blank-line
 * separators into a neighbouring opaque block, so removing a whole Typst, rule, table or media
 * block passes its first to its last byte that is not whitespace, not its node range.
 */
export type RangeEdit = { from: number; to: number; content: InlineRun[]; selection: RawSelection; historyGroup: string }
/** The source edit and the projection of its result, built without the parser. */
export type RangePlan = { transaction: DocumentTransaction; projection: Projection }

/** An endpoint and the node holding it; text endpoints carry the node's runs and the run they touch. */
export type End = { index: number; at: number; node: ProjectionNode; text?: { node: EditableNode; children: InlineNode[]; run?: LiteralRun } }
export const isTextNode = (node: ProjectionNode): node is EditableNode =>
  node.kind === 'editable' && (node.role === undefined || node.role === 'heading' || node.role === 'listItem' || node.role === 'quote')
const contentOf = (node: EditableNode) => node.contentRange ?? node.range
export const isMark = (a: InlineMark, b: InlineMark) => a.kind === b.kind && same(a.range, b.range)
// Delimiters are copied from the source, so they must be delimiters there.
// A link closes with `]` or, when its content is an argument, with `])`.
export const isCloser = (value: string) => /^(\*|_|`+|\](\s*\))?)$/.test(value)
export const isOpener = (value: string) => /^(\*|_|`+|#link\(.*\[)$/s.test(value)

/**
 * Plan an edit whose ends may lie in different runs, marks and blocks. Marks open at only one
 * end are closed or reopened around the content, the lower block's closer gives way to the
 * upper block's, and the merged block keeps the upper block's role. Ranges holding comments,
 * ends inside tables and delimiters that Typst would read as text are refused.
 */
export function planRangeEdit(projection: Projection, edit: RangeEdit, snapshot: SourceSnapshot): RangePlan | EditRejected {
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (projection.revision !== snapshot.revision) return reject('stale_revision')
  if (projection.mode !== 'visual') return reject('unsupported_edit')
  const raw = encoder.encode(snapshot.document.body), nodes = projection.nodes
  if (raw.length !== projection.byteLength) return reject('source_mismatch')
  const inBody = (at: number) => Number.isSafeInteger(at) && at >= 0 && at <= raw.length
  if (!inBody(edit.from) || !inBody(edit.to) || edit.from > edit.to) return reject('invalid_boundary')
  // An empty block where no paragraph starts gets its paragraph breaks first, as typing there does.
  const opened = openingAt(projection, snapshot, edit.from, edit.to)
  if (opened) {
    const at = intoOpened(opened, edit.from)
    const plan = planRangeEdit(opened.projection, { ...edit, from: at, to: at, selection: selectionIntoOpened(opened, edit.selection) }, opened.snapshot)
    if ('kind' in plan) return reject(plan.code)
    const transaction = closeTransaction(opened, plan.transaction)
    return transaction ? { ...plan, transaction } : reject('unsupported_edit')
  }
  if (nodes.some(node => isTable(node) && [edit.from, edit.to].some(at => node.range.from < at && at < node.range.to))) return reject('unsupported_edit')
  const start = resolve(raw, nodes, edit.from, 'from'), end = resolve(raw, nodes, edit.to, 'to')
  if (!start || !end || start.at > end.at || start.index > end.index) return reject('invalid_boundary')
  if ([start, end].some(value => value.text?.run && !verifyRun(value.text.run, raw))) return reject('source_mismatch')
  const source = (range: ByteRange) => decoder.decode(raw.subarray(range.from, range.to))
  const S = start.text?.node, E = end.text?.node, from = start.at, to = end.at

  const A = start.text?.run?.marks ?? [], B = end.text?.run?.marks ?? []
  let common = 0
  while (common < A.length && common < B.length && isMark(A[common]!, B[common]!)) common++
  const closing = A.slice(common).reverse(), opening = B.slice(common)
  const closers = closing.map(mark => source({ from: mark.contentRange.to, to: mark.range.to }))
  const openers = opening.map(mark => source({ from: mark.range.from, to: mark.contentRange.from }))
  if (!closers.every(isCloser) || !openers.every(isOpener)) return reject('unsupported_edit')
  const suffix = S ? source({ from: contentOf(S).to, to: S.range.to }) : ''
  const lowerSuffix: ByteRange = E ? { from: contentOf(E).to, to: E.range.to } : point(to)
  const moveSuffix = !!S && start.node !== end.node && source(lowerSuffix) !== suffix
  // Starting outside a text block, the lower block keeps its prefix and only the bytes before it go.
  const keepPrefix = !S && !!E
  const contentFrom = keepPrefix ? contentOf(E).from : from
  const prefix = keepPrefix ? source({ from: E.range.from, to: contentFrom }) : ''
  if (keepPrefix && E.prefixRange && !lineStartBytes(raw, from)) return reject('unsupported_edit')

  const around = literalContext(raw, contentFrom, to)
  const following = moveSuffix && lowerSuffix.from === to ? suffix + literalContext(raw, lowerSuffix.to, lowerSuffix.to).after : around.after
  const delimiters = closers.join('') + openers.join('')
  const encoded = encodeInline(edit.content, { before: around.before, after: delimiters + following, lineStart: !!prefix || lineStartBytes(raw, from, S) }, A.map(mark => mark.kind))
  if ('code' in encoded) return reject(encoded.code)
  // `*` and `_` between two word characters are text to Typst, not delimiters.
  let previous = lastScalar(encoded.raw || around.before)
  const written = [...closers, ...openers]
  for (const [index, delimiter] of written.entries()) {
    const next = written[index + 1] ?? following
    if ((delimiter === '*' || delimiter === '_') && markerInWord(previous, next)) return reject('unsupported_edit')
    previous = lastScalar(delimiter)
  }

  const insert = encoded.raw + delimiters
  let deleteFrom = from, deleteTo = to, lo = start.index, hi = end.index
  if (!S && !E && !insert) {
    // Nothing is left of the blocks: one separator next to them goes too, the following one first.
    const separator = (node: ProjectionNode | undefined) => node?.kind === 'opaque' && raw.subarray(node.range.from, node.range.to).every(blank)
    if (end.node.range.to > to) deleteTo = end.node.range.to
    else if (separator(nodes[hi + 1])) deleteTo = nodes[++hi]!.range.to
    else if (start.node.range.from < from) deleteFrom = start.node.range.from
    else if (separator(nodes[lo - 1])) deleteFrom = nodes[--lo]!.range.from
  }
  const affected = nodes.slice(lo, hi + 1)
  // A block built locally has no fresh source proof of its structure until the parser returns.
  if (affected.some(node => node.kind === 'editable' && node.structuralRevision !== undefined && node.structuralRevision !== projection.revision)) return reject('stale_revision')
  if (holdsComment(raw, affected, { from: deleteFrom, to: deleteTo }) || moveSuffix && holdsComment(raw, affected, lowerSuffix)) return reject('unsupported_edit')

  const make = (range: ByteRange, text: string): RawEdit => ({ range, expected: source(range), insert: text })
  const base: RawEdit[] = []
  if (keepPrefix && deleteFrom < E.range.from) base.push(make({ from: deleteFrom, to: E.range.from }, ''))
  base.push(make({ from: keepPrefix ? contentFrom : deleteFrom, to: deleteTo }, insert))
  if (moveSuffix) base.push(make(lowerSuffix, suffix))
  // Retained punctuation next to a joint is escaped so it keeps its display; raw code text has no escapes.
  const joints = new Set<number>()
  if (retainedJoint(raw, start, deleteFrom - 1)) joints.add(deleteFrom - 1)
  if (retainedJoint(raw, end, deleteTo)) joints.add(deleteTo)
  if (moveSuffix && lowerSuffix.from - 1 >= deleteTo && retainedJoint(raw, end, lowerSuffix.from - 1)) joints.add(lowerSuffix.from - 1)
  // Each respelled source byte range, by its start: a joint's one byte, a blank run, or a forced space escape.
  const spellings = new Map<number, { length: number; spelling: string; kind?: LiteralMap['kind'] }>([...joints].map(at => [at, { length: 1, spelling: '\\' + String.fromCharCode(raw[at]!) }]))
  // A typed space that ended its block is written plainly once the inserted text follows it.
  const plain = S && start.text?.run && deleteFrom === from ? releasedSpaceBefore(raw, S, start.text.run, from, insert || literalContext(raw, deleteTo, deleteTo).after) : undefined
  if (plain) spellings.set(plain.range.from, { length: plain.range.to - plain.range.from, spelling: plain.spelling, kind: plain.kind })
  // A deletion from a line start must not leave blanks there: Typst skips spaces, tabs and a single
  // line break at a line start and reads what follows as a marker or a new paragraph. The retained
  // run, shown as one space, becomes one escaped space when text of the same block follows it.
  if (!insert && end.text && lineStartBytes(raw, contentFrom, S ?? E)) {
    const contentEnd = contentOf(end.text.node).to
    let runEnd = deleteTo
    while (runEnd < contentEnd && blank(raw[runEnd])) runEnd++
    const owner = end.text.children.find((child): child is LiteralRun => child.kind === 'text' && child.range.from <= deleteTo && runEnd <= child.range.to)
    if (runEnd > deleteTo && runEnd < contentEnd && owner && !inCodeAt(end, deleteTo)) {
      const from = rawToDisplay(owner, deleteTo), to = rawToDisplay(owner, runEnd)
      if (from === undefined || to !== from + 1 || owner.text[from] !== ' ') return reject('unsupported_edit')
      spellings.set(deleteTo, { length: runEnd - deleteTo, spelling: encodeLiteral(' ', { before: '', after: '', lineStart: true }, false)!.raw })
    }
  }
  const escapes = [...spellings].map(([at, { length, spelling }]) => make({ from: at, to: at + length }, spelling))
  const planned = joinContiguous(raw, [...base, ...escapes].sort((a, b) => a.range.from - b.range.from || a.range.to - b.range.to))
  const guarded = guardEnumMarker(raw, planned, S ?? E)
  let edits = joinContiguous(raw, guarded.edits)
  if (keepPrefix) {
    const last = edits.findIndex(item => item.range.to >= to)
    edits = [joinEdits(raw, edits.slice(0, last + 1)), ...edits.slice(last + 1)]
  }
  const grown = edits.reduce((sum, item) => sum + size(item.insert) - item.range.to + item.range.from, 0)
  if (raw.length + grown > MAX_BODY_BYTES) return reject('limit')
  if (gluesMarker(projection, snapshot.document.body, edits)) return reject('unsupported_edit')
  const grownBefore = [...spellings].reduce((sum, [at, { length, spelling }]) => at < deleteFrom ? sum + size(spelling) - length : sum, 0)
  let caret = (keepPrefix ? deleteFrom + size(prefix) : deleteFrom) + size(encoded.raw) + grownBefore
  if (guarded.period !== undefined && guarded.period < caret) caret++

  // The local result: S..E become one block in the base edits' coordinates, then each escape is applied.
  const delta = base.filter(item => !moveSuffix || item !== base.at(-1)).reduce((sum, item) => sum + size(item.insert) - item.range.to + item.range.from, 0)
  const suffixDelta = moveSuffix ? size(suffix) - lowerSuffix.to + lowerSuffix.from : 0
  const contentAt = keepPrefix ? deleteFrom + size(prefix) : deleteFrom
  let middle: ProjectionNode[] | undefined = mergedNodes({ start, end, A, B, closing, opening, closers, openers, encoded, deleteFrom, deleteTo, contentAt,
    delta, suffixDelta, insertSize: size(insert), suffix: moveSuffix ? suffix : '', revision: projection.revision })
  const respelled = [...spellings].map(([at, { length, spelling, kind }]) => ({ at: at < deleteFrom ? at : at + delta, length, width: size(spelling), kind })).sort((a, b) => b.at - a.at)
  for (const { at, length, width, kind } of respelled) middle = middle && escapeAt(middle, at, length, width, kind)
  if (middle && guarded.period !== undefined) middle = escapeAt(middle, guarded.period, 1, 2)
  if (!middle) return reject('unsupported_edit')
  const map = editMapper(edits)
  const after = nodes.slice(hi + 1).map(node => shiftNode(node, grown, map))
  return {
    transaction: { baseRevision: snapshot.revision, origin: 'visual', edits, selection: edit.selection, selectionAfter: { anchor: caret, head: caret, affinity: 'after' }, historyGroup: edit.historyGroup },
    projection: { ...projection, revision: projection.revision + 1, byteLength: raw.length + grown, nodes: [...nodes.slice(0, lo), ...middle, ...after],
      ...moveProjectionOffsets(projection, map.point),
      diagnostics: projection.diagnostics.map(diagnostic => ({ ...diagnostic, range: map.range(diagnostic.range) })) },
  }
}

/** Whether raw byte `at` lies in a code run of the endpoint's block. */
export function inCodeAt(value: End, at: number): boolean {
  return !!value.text?.children.some(child => child.kind === 'text' && child.range.from <= at && at < child.range.to && child.marks.some(mark => mark.kind === 'code'))
}
/** Retained punctuation next to a joint is escaped so it keeps its display; raw code text has no escapes. */
export function retainedJoint(raw: Uint8Array, value: End | undefined, at: number): boolean {
  return !!value?.text && jointByte(raw, value.text.node, at) && !inCodeAt(value, at)
}

/**
 * The node holding an endpoint. Text nodes come first: inside or at the edge of a literal run,
 * or at a content edge; a block's outer edge counts as its content edge. Another block is held
 * at its first or last byte that is not whitespace, so separators beside it stay. A text node of
 * whitespace alone, such as the line ending between two list items, is not shown as a block, so
 * it holds the endpoint only when no other text node does.
 */
export function resolve(raw: Uint8Array, nodes: ProjectionNode[], at: number, side: 'from' | 'to'): End | undefined {
  const order = nodes.map((_, index) => side === 'from' ? index : nodes.length - 1 - index)
  let whitespace: End | undefined
  for (const index of order) {
    const node = nodes[index]!
    if (!isTextNode(node) || at < node.range.from || at > node.range.to) continue
    const content = contentOf(node)
    const inner = at === node.range.from ? Math.max(at, content.from) : at === node.range.to ? Math.min(at, content.to) : at
    if (inner < content.from || inner > content.to) continue
    const children = inlineNodes(node)
    const runs = children.filter((child): child is LiteralRun => child.kind === 'text' && child.range.from <= inner && inner <= child.range.to && rawToDisplay(child, inner) !== undefined)
    const run = side === 'from' ? runs[0] : runs.at(-1)
    if (!run && inner !== content.from && inner !== content.to) continue
    const found: End = { index, at: inner, node, text: { node, children, run } }
    if (node.range.from === node.range.to || !raw.subarray(node.range.from, node.range.to).every(blank)) return found
    whitespace ??= found
  }
  if (whitespace) return whitespace
  for (const index of order) {
    const node = nodes[index]!
    if (isTextNode(node) || at < node.range.from || at > node.range.to) continue
    const { first, last } = trimmed(raw, node.range)
    if (first === last) continue
    if (side === 'from' && at <= first) return { index, at: first, node }
    if (side === 'to' && at >= last) return { index, at: last, node }
  }
  return undefined
}

/**
 * Whether deleting `range` touches a comment: parser trivia overlapping it or a line comment
 * ending where it starts, or comment syntax in an opaque node it covers in part. An opaque
 * node covered from its first to its last non-whitespace byte goes whole, comments included.
 */
export function holdsComment(raw: Uint8Array, nodes: ProjectionNode[], range: ByteRange): boolean {
  const syntax = (from: number, to: number) => {
    for (let at = from; at + 1 < to; at++) if (raw[at] === 47 && (raw[at + 1] === 47 || raw[at + 1] === 42)) return true
    return false
  }
  function partial(box: ByteRange): boolean {
    const from = Math.max(range.from, box.from), to = Math.min(range.to, box.to)
    if (from >= to) return false
    const { first, last } = trimmed(raw, box)
    return !(range.from <= first && last <= range.to) && syntax(from, to)
  }
  const touches = (trivia: ByteRange) => trivia.from < range.to && trivia.to > range.from || trivia.to === range.from && raw[trivia.from] === 47 && raw[trivia.from + 1] === 47
  for (const node of nodes) {
    if (Math.max(range.from, node.range.from) > Math.min(range.to, node.range.to)) continue
    if (node.kind === 'opaque') { if (partial(node.range)) return true; continue }
    const trivia = isTable(node) ? [...node.table.trivia, ...(node.table.kind === 'literal' ? node.table.cells.flatMap(cell => cell.trivia ?? []) : [])] : node.trivia ?? []
    if (trivia.some(touches)) return true
    if (!isTable(node) && inlineNodes(node).some(child => child.kind === 'opaque' && partial(child.range))) return true
  }
  return false
}
/** The first and the end of the last byte of `range` that are not whitespace. */
function trimmed(raw: Uint8Array, range: ByteRange): { first: number; last: number } {
  let first = range.from, last = range.to
  while (first < last && blank(raw[first])) first++
  while (last > first && blank(raw[last - 1])) last--
  return { first, last }
}

type Merge = {
  start: End; end: End; A: InlineMark[]; B: InlineMark[]; closing: InlineMark[]; opening: InlineMark[]; closers: string[]; openers: string[]
  encoded: EncodedCell; deleteFrom: number; deleteTo: number; contentAt: number; delta: number; suffixDelta: number; insertSize: number; suffix: string; revision: number
}
/**
 * The nodes replacing S..E before any escape: whitespace left of a block the edit starts in,
 * the merged block (none when nothing is left), and whitespace right of a block it ends in.
 * Retained bytes right of the deletion move by `delta`; marks open at one end only end at
 * their written closer or start at their written opener.
 */
function mergedNodes(plan: Merge): ProjectionNode[] {
  const { start, end, A, B, deleteFrom, deleteTo, contentAt, delta } = plan
  const S = start.text?.node, E = end.text?.node
  const right = (value: ByteRange): ByteRange => ({ from: value.from + delta, to: value.to + delta })
  let cursor = contentAt + size(plan.encoded.raw)
  const closed = plan.closing.map((mark, index) => { const contentTo = cursor; cursor += size(plan.closers[index]!); return { mark, contentTo, to: cursor } })
  const opened = plan.opening.map((mark, index) => { const from = cursor; cursor += size(plan.openers[index]!); return { mark, from, contentFrom: cursor } })
  function mark(value: InlineMark): InlineMark {
    const close = closed.find(item => isMark(item.mark, value)), open = opened.find(item => isMark(item.mark, value))
    const kept = A.some(item => isMark(item, value)) || value.range.from < deleteFrom
    const moved = B.some(item => isMark(item, value)) || value.range.to > deleteTo
    return { ...value,
      range: { from: open ? open.from : kept ? value.range.from : value.range.from + delta, to: close ? close.to : moved ? value.range.to + delta : value.range.to },
      contentRange: { from: open ? open.contentFrom : kept ? value.contentRange.from : value.contentRange.from + delta,
        to: close ? close.contentTo : moved ? value.contentRange.to + delta : value.contentRange.to } }
  }
  function moved(child: InlineNode, offset: number): InlineNode {
    const shift = (value: ByteRange) => offset ? right(value) : { ...value }
    if (child.kind !== 'text') return { ...child, range: shift(child.range) }
    return { ...child, range: shift(child.range), maps: child.maps.map(map => ({ ...map, range: shift(map.range) })), marks: child.marks.map(mark) }
  }
  const empty = (child: InlineNode) => child.kind === 'text' && !child.text
  const children: InlineNode[] = []
  for (const child of start.text?.children ?? []) {
    if (child === start.text!.run) {
      const at = rawToDisplay(child, start.at)!
      if (at) children.push(moved(sliceRun(child, 0, at), 0))
    } else if (child.range.to <= deleteFrom && !empty(child)) children.push(moved(child, 0))
  }
  for (const child of plan.encoded.children) {
    const value = offsetInline(child, contentAt)
    children.push(value.kind === 'text' ? { ...value, marks: [...A.map(mark), ...value.marks] } : value)
  }
  for (const child of end.text?.children ?? []) {
    if (child === end.text!.run) {
      const at = rawToDisplay(child, end.at)!
      if (at < child.text.length) children.push(moved(sliceRun(child, at, child.text.length), delta))
    } else if (child.range.from >= deleteTo && !empty(child)) children.push(moved(child, delta))
  }
  const result: ProjectionNode[] = []
  if (!S && start.node.range.from < deleteFrom) result.push({ kind: 'opaque', range: { from: start.node.range.from, to: deleteFrom }, reason: 'paragraph_separator' })
  const owner = S ?? E
  if (owner || children.length) {
    const rangeFrom = S ? S.range.from : deleteFrom
    const contentFrom = S ? contentOf(S).from : contentAt
    const contentTo = E ? contentOf(E).to + delta : contentAt + plan.insertSize
    const rangeTo = E ? E.range.to + delta + plan.suffixDelta : contentTo + size(plan.suffix)
    const merged = joinRuns(children)
    if (!merged.length) merged.push({ kind: 'text', range: point(contentFrom), text: '', maps: [{ kind: 'identity', range: point(contentFrom), display: point(0) }], marks: [] })
    const node: EditableNode = { kind: 'editable', range: { from: rangeFrom, to: rangeTo }, text: displayText(merged), children: merged, structuralRevision: plan.revision }
    if (owner) {
      for (const key of ['role', 'level', 'ordered', 'number'] as const) if (owner[key] !== undefined) Object.assign(node, { [key]: owner[key] })
      if (owner.contentRange) node.contentRange = { from: contentFrom, to: contentTo }
      if (owner.prefixRange) node.prefixRange = S ? { ...owner.prefixRange } : { from: rangeFrom, to: contentFrom }
      // A block the parser left ambiguous or holding comments only allows literal edits until it parses again.
      const restricted = [S, E].some(value => value?.capabilities?.length === 1 && value.capabilities[0] === 'replace')
      if (restricted) node.capabilities = ['replace']
      else if (owner.capabilities) node.capabilities = [...owner.capabilities]
      const trivia = [...(S?.trivia ?? []).filter(item => item.to <= deleteFrom), ...(E?.trivia ?? []).filter(item => item.from >= deleteTo).map(right)]
      if (trivia.length) node.trivia = trivia
    }
    result.push(node)
  }
  if (!E && end.node.range.to > deleteTo) {
    const shift = delta + plan.suffixDelta
    result.push({ kind: 'opaque', range: { from: deleteTo + shift, to: end.node.range.to + shift }, reason: 'paragraph_separator' })
  }
  return result
}
/** Display range [begin, finish) of a run, a non-empty one, with its own maps and marks. */
export function sliceRun(run: LiteralRun, begin: number, finish: number): LiteralRun {
  const maps = sliceMaps(run, begin, finish).map(map => ({ ...map, display: { from: map.display.from - begin, to: map.display.to - begin } }))
  return { ...run, text: run.text.slice(begin, finish), range: { from: maps[0]!.range.from, to: maps.at(-1)!.range.to }, maps }
}
/** Adjacent runs with the same marks become one run, as the parser writes them. */
export function joinRuns(children: InlineNode[]): InlineNode[] {
  const sameMarks = (a: InlineMark[], b: InlineMark[]) => a.length === b.length
    && a.every((mark, index) => isMark(mark, b[index]!) && same(mark.contentRange, b[index]!.contentRange) && mark.href === b[index]!.href)
  const result: InlineNode[] = []
  for (const child of children) {
    const prior = result.at(-1)
    if (child.kind === 'text' && prior?.kind === 'text' && prior.range.to === child.range.from && sameMarks(prior.marks, child.marks)) {
      const offset = prior.text.length
      result[result.length - 1] = { ...prior, text: prior.text + child.text, range: { from: prior.range.from, to: child.range.to },
        maps: compactMaps([...prior.maps, ...child.maps.map(map => ({ ...map, display: { from: map.display.from + offset, to: map.display.to + offset } }))]) }
    } else result.push(child)
  }
  return result
}
/**
 * Respell the `length` source bytes at `at` as one spelling `width` bytes long, an escape unless
 * `kind` says otherwise: the maps over those bytes become one map of that kind and every later
 * byte moves. Undefined when no literal run holds
 * the range on display boundaries.
 */
export function escapeAt(nodes: ProjectionNode[], at: number, length: number, width: number, kind: LiteralMap['kind'] = 'escape'): ProjectionNode[] | undefined {
  const end = at + length, shift = width - length
  const moved = (value: number) => value >= end ? value + shift : value
  const range = (value: ByteRange): ByteRange => ({ from: moved(value.from), to: moved(value.to) })
  let found = false
  function maps(run: LiteralRun): LiteralMap[] {
    const from = run.range.from <= at && end <= run.range.to ? rawToDisplay(run, at) : undefined
    const to = from === undefined ? undefined : rawToDisplay(run, end)
    if (from === undefined || to === undefined || to <= from) return run.maps.map(map => ({ ...map, range: range(map.range) }))
    found = true
    return compactMaps([
      ...sliceMaps(run, 0, from),
      { kind, range: { from: at, to: at + width }, display: { from, to } },
      ...sliceMaps(run, to, run.text.length).map(map => ({ ...map, range: range(map.range) })),
    ])
  }
  const result = nodes.map((node): ProjectionNode => {
    if (node.kind !== 'editable') return { ...node, range: range(node.range) }
    const value: EditableNode = { ...node, range: range(node.range), children: inlineNodes(node).map(child => child.kind !== 'text' ? { ...child, range: range(child.range) }
      : { ...child, range: range(child.range), maps: maps(child), marks: child.marks.map(mark => ({ ...mark, range: range(mark.range), contentRange: range(mark.contentRange) })) }) }
    if (node.contentRange) value.contentRange = range(node.contentRange)
    if (node.prefixRange) value.prefixRange = range(node.prefixRange)
    if (node.trivia) value.trivia = node.trivia.map(range)
    // A media block is an atom, so an escape never falls inside one; its details move with its start.
    if (node.media) value.media = moveMedia(node.media, moved(node.range.from) - node.range.from)
    return value
  })
  return found ? result : undefined
}
/** A node wholly after every edit, moved by the edits' size change. */
export function shiftNode(node: ProjectionNode, offset: number, map: ReturnType<typeof editMapper>): ProjectionNode {
  const range = (value: ByteRange): ByteRange => ({ from: value.from + offset, to: value.to + offset })
  if (node.kind === 'opaque') return { ...node, range: range(node.range) }
  if (isTable(node)) return mapTableNode(node, map)
  const result: EditableNode = { ...node, range: range(node.range) }
  if (node.contentRange) result.contentRange = range(node.contentRange)
  if (node.prefixRange) result.prefixRange = range(node.prefixRange)
  if (node.trivia) result.trivia = node.trivia.map(range)
  if (node.children) result.children = node.children.map(child => offsetInline(child, offset))
  if (node.media) result.media = moveMedia(node.media, offset)
  return result
}
