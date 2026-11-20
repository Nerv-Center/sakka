/**
 * Plans pasted blocks into the source as one edit, with the projection of its result built without
 * the parser. One block goes in inline through the range planner, except a heading or list item
 * over a paragraph's whole visible text, which turns the paragraph into it; several blocks split
 * the block they land in. Pasted text is always escaped as text, never read as Typst.
 */
import { displayText, guardEnumMarker, inlineNodes, joinEdits, literalContext, rawToDisplay, releasedSpaceBefore, verifyRun } from './projection'
import { escapeAt, holdsComment, isCloser, isMark, isOpener, joinRuns, planRangeEdit, resolve, retainedJoint, shiftNode, sliceRun, type End, type RangePlan } from './range-edit'
import { gluesMarker } from './marker-guard'
import { closeTransaction, intoOpened, openingAt, selectionIntoOpened } from './paragraph-opening'
import { moveProjectionOffsets } from './projection-offsets'
import { createCoordinates } from './source-coordinates'
import { MAX_BODY_BYTES } from './source-session'
import { encodeInline } from './table-content'
import { editMapper, isTable, offsetInline } from './table-projection'
import type { InlineRun } from './clipboard'
import type { PastedBlock } from './clipboard-content'
import type { EditRejected, RawSelection, SourceSnapshot } from './document-types'
import type { ByteRange, EditableNode, InlineMark, InlineNode, LiteralRun, ProjectionCapability, ProjectionNode, Projection, RawEdit } from './types'

const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true })
const size = (text: string) => encoder.encode(text).length
const same = (a: ByteRange, b: ByteRange) => a.from === b.from && a.to === b.to
const contentOf = (node: EditableNode) => node.contentRange ?? node.range
const LIST_CAPABILITIES: ProjectionCapability[] = ['replace', 'paragraph', 'break', 'inlineMark', 'link']
/** Characters at which Typst ends a line: vertical tab, form feed, next line, line and paragraph separators. */
const LINE_ENDS = /[\v\f\u0085\u{2028}\u{2029}]/u
/** Every other C0 control character except tab, line feed and carriage return. */
// eslint-disable-next-line no-control-regex
const CONTROLS = /[\u0000-\u0008\u000e-\u001f]/g
const LONE_SURROGATE = /[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/
class Refused extends Error {}

type Kind = { role?: 'heading' | 'listItem'; level?: number; ordered?: boolean; prefix: string }

/**
 * Plan pasted blocks over raw bytes [from, to). The first block's content joins the text before
 * `from` and that block keeps its role, except in a paragraph with no text before `from`: there the
 * first block keeps its own kind. Middle blocks become new blocks; the last block's content is
 * followed by the text after `to` and that block takes the last pasted block's kind. One block goes
 * in inline, except a heading or list item over a paragraph's whole visible text, which turns the
 * paragraph into it; a trailing line ending the paragraph holds stays after it. A line that cannot
 * take that block gets it inline. Inside a list item, pasted paragraphs and headings become items
 * of its kind. The first block's content takes the marks open at `from` and the last block's
 * content those open at `to`.
 */
export function planPaste(projection: Projection, range: { from: number; to: number }, blocks: PastedBlock[], snapshot: SourceSnapshot, selection: RawSelection, historyGroup: string): RangePlan | EditRejected {
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (projection.revision !== snapshot.revision) return reject('stale_revision')
  if (projection.mode !== 'visual') return reject('unsupported_edit')
  const raw = encoder.encode(snapshot.document.body)
  if (raw.length !== projection.byteLength) return reject('source_mismatch')
  const inBody = (at: number) => Number.isSafeInteger(at) && at >= 0 && at <= raw.length
  if (!inBody(range.from) || !inBody(range.to) || range.from > range.to) return reject('invalid_boundary')
  const pasted = cleanPaste(blocks)
  if (!pasted?.length) return reject('unsupported_edit')
  // An empty block where no paragraph starts gets its paragraph breaks first, as typing there does.
  const opened = openingAt(projection, snapshot, range.from, range.to)
  if (opened) {
    const at = intoOpened(opened, range.from)
    const plan = planPaste(opened.projection, { from: at, to: at }, blocks, opened.snapshot, selectionIntoOpened(opened, selection), historyGroup)
    if ('kind' in plan) return reject(plan.code)
    const transaction = closeTransaction(opened, plan.transaction)
    return transaction ? { ...plan, transaction } : reject('unsupported_edit')
  }
  // Escapes only add bytes, so the display text alone bounds the result from below.
  const shown = pasted.reduce((sum, block) => sum + size(textOf(block.content)), 0)
  if (raw.length - (range.to - range.from) + shown > MAX_BODY_BYTES) return reject('limit')

  const start = resolve(raw, projection.nodes, range.from, 'from'), end = resolve(raw, projection.nodes, range.to, 'to')
  const inCode = (value: End | undefined) => !!value?.text?.run?.marks.some(mark => mark.kind === 'code')
  // A lone heading or list item over a paragraph's whole visible text turns the paragraph into it.
  const S = start?.text?.node
  const line = pasted.length === 1 && pasted[0]!.kind !== 'paragraph' && !!S && !S.role && S === end?.text?.node
    && range.from === contentOf(S).from && (range.to === contentOf(S).to || range.to === visibleEnd(raw, S))
  const inline = () => {
    let content = pasted[0]!.content
    // Raw code holds one line of text: marks are dropped, and a link keeps only its text.
    if (inCode(start)) {
      const text = plainText(content)
      if (text === undefined || /[\r\n`]/.test(text)) return reject('unsupported_edit')
      content = [{ kind: 'text', text }]
    }
    return planRangeEdit(projection, { ...range, content, selection, historyGroup }, snapshot)
  }
  if (pasted.length === 1 && !line) return inline()
  if (!start || !end) return reject('invalid_boundary')
  if (inCode(start) || inCode(end)) return reject('unsupported_edit')
  if (projection.nodes.some(node => isTable(node) && [range.from, range.to].some(at => node.range.from < at && at < node.range.to))) return reject('unsupported_edit')
  const planned = planBlocks({ projection, raw, start, end, blocks: pasted, line, snapshot, selection, historyGroup }, reject)
  // A line that cannot take the block, such as a list item before an indented line, gets it inline.
  return line && 'kind' in planned ? inline() : planned
}

/** Where a paragraph's visible text ends: before the single trailing line ending its node holds and shows as a space. */
function visibleEnd(raw: Uint8Array, node: EditableNode): number {
  const to = contentOf(node).to, last = inlineNodes(node).at(-1)
  const map = last?.kind === 'text' ? last.maps.at(-1) : undefined
  return map?.kind === 'space' && map.range.to === to && raw.subarray(map.range.from, to).some(lineEnd) ? map.range.from : to
}

/** `line`: one heading or list item that turns the paragraph holding the paste into it. */
type Plan = { projection: Projection; raw: Uint8Array; start: End; end: End; blocks: PastedBlock[]; line: boolean; snapshot: SourceSnapshot; selection: RawSelection; historyGroup: string }

function planBlocks(plan: Plan, reject: (code: EditRejected['code']) => EditRejected): RangePlan | EditRejected {
  const { projection, raw, start, end, blocks } = plan, revision = projection.revision
  if (!start.text || !end.text || start.at > end.at || start.index > end.index) return reject('unsupported_edit')
  const S = start.text.node, E = end.text.node, from = start.at, to = end.at
  // A quote's closer and a block suffix cannot follow other blocks.
  if (S.role === 'quote' || E.role === 'quote' || contentOf(E).to !== E.range.to) return reject('unsupported_edit')
  if (S.role && (!S.prefixRange || !same(S.prefixRange, { from: S.range.from, to: contentOf(S).from }))) return reject('unsupported_edit')
  if ([start, end].some(value => value.text?.run && !verifyRun(value.text.run, raw))) return reject('source_mismatch')
  const affected = projection.nodes.slice(start.index, end.index + 1)
  // A block built locally has no fresh source proof of its structure until the parser returns.
  if (affected.some(node => node.kind === 'editable' && node.structuralRevision !== undefined && node.structuralRevision !== revision)) return reject('stale_revision')
  if (holdsComment(raw, affected, { from, to })) return reject('unsupported_edit')
  const source = (value: ByteRange) => decoder.decode(raw.subarray(value.from, value.to))

  // Marks open at `from` close after the first block; marks open at `to` reopen before the last block's content.
  // A closer is followed by a line ending and an opener follows a line start or a prefix, so none sits inside a word.
  // A marker kept at either edge must not end up between two word characters (`gluesMarker`).
  const A = start.text.run?.marks ?? [], B = end.text.run?.marks ?? []
  const closing = [...A].reverse(), closers = closing.map(mark => source({ from: mark.contentRange.to, to: mark.range.to }))
  const openers = B.map(mark => source({ from: mark.range.from, to: mark.contentRange.from }))
  if (!closers.every(isCloser) || !openers.every(isOpener)) return reject('unsupported_edit')
  const eol = createCoordinates(plan.snapshot.document.body).paragraphSeparator(from)
  if (typeof eol !== 'string') return reject('invalid_boundary')

  const kinds = blocks.map(block => kindOf(block, S))
  const ending = lineEnding(projection, end, raw, kinds.at(-1)!)
  if (!ending) return reject('unsupported_edit')
  // With nothing of a paragraph before `from`, the first block keeps its own kind; one block on
  // the line route is then the last as well.
  const own = !S.role && from === contentOf(S).from, single = plan.line
  const roles = [own ? kinds[0]!.role : S.role as Kind['role'], ...kinds.slice(1).map(kind => kind.role)]
  // Neighbouring list items are one list; every other pair of blocks is separated by a blank line.
  const separators = roles.map((role, index) => index && roles[index - 1] === 'listItem' && role === 'listItem' ? eol : eol + eol)
  const around = literalContext(raw, from, to, S)
  const closed = closers.join(''), opened = openers.join('')
  const prefix = own ? kinds[0]!.prefix : ''
  const first = single ? undefined : encodeInline(blocks[0]!.content, prefix
    ? { before: prefix, after: closed + separators[1], lineStart: true }
    : { before: around.before, after: closed + separators[1], lineStart: around.lineStart }, A.map(mark => mark.kind))
  if (first && 'code' in first) return reject(first.code)

  // Nodes in the coordinates after the paste, before any retained byte is respelled.
  let insert = first ? prefix + first.raw + closed : '', at = from + size(insert)
  const nodes: ProjectionNode[] = first ? [upperNode(start, from, first.children, closing, closers, at, revision, own ? kinds[0] : undefined)] : []
  let caret = at, lastNode: EditableNode | undefined
  for (let index = single ? 0 : 1; index < blocks.length; index++) {
    const kind = kinds[index]!, last = index === blocks.length - 1, separator = index ? separators[index]! : ''
    if (separator) nodes.push(separatorNode({ from: at, to: at + size(separator) }, separator === eol, revision))
    const blockFrom = at + size(separator), lead = kind.prefix + (last ? opened : '')
    // After `*` or `_` a marker is text; after a link's `[` it starts a line again.
    const encoded = encodeInline(blocks[index]!.content, last
      ? { before: lead, after: around.after, lineStart: !opened || /\[[ \t]*$/.test(opened) }
      : { before: lead, after: separators[index + 1]!, lineStart: true }, last ? B.map(mark => mark.kind) : [])
    if ('code' in encoded) return reject(encoded.code)
    insert += separator + lead + encoded.raw
    const contentFrom = blockFrom + size(kind.prefix), encodedAt = blockFrom + size(lead)
    at = encodedAt + size(encoded.raw)
    if (!last) { nodes.push(blockNode(kind, blockFrom, contentFrom, at, encoded.children.map(child => offsetInline(child, encodedAt)), revision)); continue }
    caret = at
    const lower = lowerNode({ end, to, kind, blockFrom, contentFrom, encodedAt, children: encoded.children, openers, delta: at - to, revision, ...ending })
    lastNode = lower[0]
    nodes.push(...lower)
  }
  const delta = size(insert) - (to - from)

  const make = (value: ByteRange, text: string): RawEdit => ({ range: value, expected: source(value), insert: text })
  const joints = [from - 1, to].filter((value, index) => retainedJoint(raw, index ? end : start, value))
  // A typed space that ended the block is written plainly once the pasted text follows it.
  const plain = start.text.run ? releasedSpaceBefore(raw, S, start.text.run, from, insert) : undefined
  const base = [make({ from, to }, insert), ...joints.map(value => make({ from: value, to: value + 1 }, '\\' + String.fromCharCode(raw[value]!))),
    ...(plain ? [make(plain.range, plain.spelling)] : [])].sort((a, b) => a.range.from - b.range.from)
  const guarded = guardEnumMarker(raw, base, S)
  const edits = [joinEdits(raw, guarded.edits)]
  if (gluesMarker(projection, plan.snapshot.document.body, edits)) return reject('unsupported_edit')
  const grown = size(edits[0]!.insert) - edits[0]!.range.to + edits[0]!.range.from
  if (raw.length + grown > MAX_BODY_BYTES) return reject('limit')

  let middle: ProjectionNode[] | undefined = nodes
  for (const value of joints.map(item => item < from ? item : item + delta).sort((a, b) => b - a)) middle = middle && escapeAt(middle, value, 1, 2)
  const shrink = plain ? plain.range.to - plain.range.from - size(plain.spelling) : 0
  if (middle && plain) middle = escapeAt(middle, plain.range.from, plain.range.to - plain.range.from, size(plain.spelling), plain.kind)
  if (middle && guarded.period !== undefined) middle = escapeAt(middle, guarded.period, 1, 2)
  if (!middle || !lastNode) return reject('unsupported_edit')
  if (joints.includes(from - 1)) caret++
  caret -= shrink
  if (guarded.period !== undefined && guarded.period < caret) caret++
  const map = editMapper(edits)
  const after = projection.nodes.slice(end.index + (ending.absorb ? 2 : 1)).map(node => shiftNode(node, grown, map))
  return {
    transaction: { baseRevision: plan.snapshot.revision, origin: 'visual', edits, selection: plan.selection, selectionAfter: { anchor: caret, head: caret, affinity: 'after' }, historyGroup: plan.historyGroup },
    projection: { ...projection, revision: revision + 1, byteLength: raw.length + grown, nodes: [...projection.nodes.slice(0, start.index), ...middle, ...after],
      ...moveProjectionOffsets(projection, map.point),
      diagnostics: projection.diagnostics.map(diagnostic => ({ ...diagnostic, range: map.range(diagnostic.range) })) },
  }
}

/** The block a pasted block becomes. Inside a list item, paragraphs and headings become items of its kind; new ordered items use `+`. */
function kindOf(block: PastedBlock, S: EditableNode): Kind {
  const item = (ordered: boolean): Kind => ({ role: 'listItem', ordered, prefix: ordered ? '+ ' : '- ' })
  if (block.kind === 'listItem') return item(block.ordered)
  if (S.role === 'listItem') return item(!!S.ordered)
  if (block.kind === 'heading') return { role: 'heading', level: block.level, prefix: '='.repeat(block.level) + ' ' }
  return { prefix: '' }
}

/**
 * The block holding `from`: its text before `from`, the first block's content, and closers for the
 * marks open at `from`. Given a `kind`, nothing comes before `from` and the block takes that kind.
 */
function upperNode(start: End, from: number, encoded: InlineNode[], closing: InlineMark[], closers: string[], end: number, revision: number, kind?: Kind): EditableNode {
  const S = start.text!.node
  let cursor = end - closers.reduce((sum, closer) => sum + size(closer), 0)
  const ends = closing.map((mark, index) => { const contentTo = cursor; cursor += size(closers[index]!); return { mark, contentTo, to: cursor } })
  const close = (mark: InlineMark): InlineMark => {
    const found = ends.find(item => isMark(item.mark, mark))
    return found ? { ...mark, range: { from: mark.range.from, to: found.to }, contentRange: { from: mark.contentRange.from, to: found.contentTo } } : { ...mark }
  }
  const retag = (child: InlineNode): InlineNode => child.kind === 'text' ? { ...child, marks: child.marks.map(close) } : { ...child }
  const children: InlineNode[] = []
  for (const child of start.text!.children) {
    if (child === start.text!.run) {
      const at = rawToDisplay(child, from)!
      if (at) children.push(retag(sliceRun(child, 0, at)))
    } else if (child.range.to <= from && !(child.kind === 'text' && !child.text)) children.push(retag(child))
  }
  const open = closing.slice().reverse().map(close), contentFrom = from + size(kind?.prefix ?? '')
  for (const child of encoded) {
    const value = offsetInline(child, contentFrom)
    children.push(value.kind === 'text' ? { ...value, marks: [...open, ...value.marks] } : value)
  }
  if (kind?.role) return blockNode(kind, S.range.from, contentFrom, end, children, revision)
  const merged = joinRuns(children)
  const node: EditableNode = { kind: 'editable', range: { from: S.range.from, to: end }, text: displayText(merged), children: merged, structuralRevision: revision }
  for (const key of ['role', 'level', 'ordered', 'number'] as const) if (S[key] !== undefined) Object.assign(node, { [key]: S[key] })
  if (S.contentRange) node.contentRange = { from: S.contentRange.from, to: end }
  if (S.prefixRange) node.prefixRange = { ...S.prefixRange }
  if (S.capabilities) node.capabilities = [...S.capabilities]
  const trivia = (S.trivia ?? []).filter(item => item.to <= from)
  if (trivia.length) node.trivia = trivia
  return node
}

/** A new block of the given kind over [blockFrom, to) with its content from `contentFrom`. */
function blockNode(kind: Kind, blockFrom: number, contentFrom: number, to: number, children: InlineNode[], revision: number): EditableNode {
  const merged = joinRuns(children)
  const node: EditableNode = { kind: 'editable', range: { from: blockFrom, to }, text: displayText(merged), children: merged, structuralRevision: revision }
  if (!kind.role) return node
  node.role = kind.role
  node.contentRange = { from: contentFrom, to }
  node.prefixRange = { from: blockFrom, to: contentFrom }
  if (kind.role === 'heading') node.level = kind.level
  else { node.ordered = kind.ordered; node.capabilities = [...LIST_CAPABILITIES] }
  return node
}

type Ending = { cut?: number; absorb?: EditableNode }
const lineEnd = (byte: number) => byte === 10 || byte === 13
/**
 * How the last block meets what follows when the paste changes the kind of the block holding `to`.
 * Typst ends a heading at its line ending, and a list item at a line ending not followed by
 * indentation; a paragraph runs on over a single line ending. A new heading or list item is
 * `cut` at that line ending, and the rest of the old block stays: a whitespace node, or a
 * paragraph holding the rest of a wrapped one. A new paragraph takes in the whitespace node after
 * a heading or list item when a heading, list item or the end of the body follows it. Undefined
 * when Typst would join a line the user did not paste into the new paragraph, nest a list under
 * the new item, or the rest holds a block or a comment.
 */
function lineEnding(projection: Projection, end: End, raw: Uint8Array, kind: Kind): Ending | undefined {
  const E = end.text!.node
  if (kind.role === E.role) return {}
  if (kind.role) {
    for (const child of end.text!.children) {
      if (child.kind !== 'text') continue
      for (const map of child.maps) {
        const bytes = raw.subarray(map.range.from, map.range.to)
        if (map.range.from < end.at || !bytes.some(lineEnd)) continue
        if (map.kind !== 'space') return undefined
        // Spaces or tabs after the line ending: the next line continues a list item, or nests a list under it.
        const indented = !lineEnd(bytes[bytes.length - 1]!)
        if (kind.role === 'listItem' && indented) {
          if (map.range.to === E.range.to) return undefined
          continue
        }
        const cut = map.range.from
        const rest = end.text!.children.some(item => item.kind !== 'text' && item.range.from >= cut) || (E.trivia ?? []).some(item => item.to > cut)
        // Bold, emphasis, code or a link across the line ending keeps the block going past it.
        const across = end.text!.children.some(item => item.kind === 'text' && item.marks.some(mark => mark.range.from < cut && cut < mark.range.to))
        return rest || across ? undefined : { cut }
      }
    }
    // An indented line after a single line ending after the block would continue the new list item.
    return kind.role === 'listItem' && indentedLineAfter(raw, E.range.to) ? undefined : {}
  }
  const next = projection.nodes[end.index + 1]
  if (!next || next.range.from !== E.range.to) return {}
  if (next.kind === 'opaque') return raw.subarray(next.range.from, next.range.to).every(byte => byte === 32 || byte === 9 || lineEnd(byte)) ? {} : undefined
  if (next.kind !== 'editable' || next.role || next.text.trim()) return undefined
  const following = projection.nodes[end.index + 2]
  return !following || following.kind === 'editable' && (following.role === 'heading' || following.role === 'listItem') ? { absorb: next } : undefined
}

/**
 * Whether the bytes at `at` are spaces or tabs, a line ending, any blank lines, then an indented
 * line of text. Blank lines do not end a list item, so that line would still continue it.
 */
function indentedLineAfter(raw: Uint8Array, at: number): boolean {
  const blank = (byte: number | undefined) => byte === 32 || byte === 9
  while (blank(raw[at])) at++
  for (;;) {
    if (raw[at] === 13 && raw[at + 1] === 10) at += 2
    else if (raw[at] !== undefined && lineEnd(raw[at]!)) at++
    else return false
    const start = at
    while (blank(raw[at])) at++
    if (raw[at] === undefined) return false
    if (!lineEnd(raw[at]!)) return at > start
  }
}

type Lower = Ending & { end: End; to: number; kind: Kind; blockFrom: number; contentFrom: number; encodedAt: number; children: InlineNode[]; openers: string[]; delta: number; revision: number }
/**
 * The last pasted block: its prefix, openers for the marks open at `to`, its content and the text
 * after `to` up to `cut`, with the whitespace node it takes in. A cut leaves the rest of the old
 * block as a block of its own.
 */
function lowerNode(plan: Lower): EditableNode[] {
  const { end, to, delta } = plan, E = end.text!.node, B = end.text!.run?.marks ?? []
  let cursor = plan.contentFrom
  const starts = B.map((mark, index) => { const from = cursor; cursor += size(plan.openers[index]!); return { mark, from, contentFrom: cursor } })
  const shift = (value: ByteRange): ByteRange => ({ from: value.from + delta, to: value.to + delta })
  const open = (mark: InlineMark): InlineMark => {
    const found = starts.find(item => isMark(item.mark, mark))
    return found ? { ...mark, range: { from: found.from, to: mark.range.to + delta }, contentRange: { from: found.contentFrom, to: mark.contentRange.to + delta } }
      : { ...mark, range: shift(mark.range), contentRange: shift(mark.contentRange) }
  }
  const moved = (child: InlineNode): InlineNode => child.kind !== 'text' ? { ...child, range: shift(child.range) }
    : { ...child, range: shift(child.range), maps: child.maps.map(map => ({ ...map, range: shift(map.range) })), marks: child.marks.map(open) }
  const inherited = B.map(open)
  const children: InlineNode[] = plan.children.map(child => {
    const value = offsetInline(child, plan.encodedAt)
    return value.kind === 'text' ? { ...value, marks: [...inherited, ...value.marks] } : value
  })
  const cut = plan.cut ?? E.range.to, rest: InlineNode[] = []
  for (const child of end.text!.children) {
    if (child.kind === 'text' && !child.text) continue
    const begin = child === end.text!.run ? rawToDisplay(child, to)! : child.range.from >= to ? 0 : undefined
    if (begin === undefined) continue
    if (child.range.to <= cut) {
      if (!begin) children.push(moved(child))
      else if (begin < (child as LiteralRun).text.length) children.push(moved(sliceRun(child as LiteralRun, begin, (child as LiteralRun).text.length)))
      continue
    }
    if (child.range.from >= cut && !begin) { rest.push(moved(child)); continue }
    // A text run across the cut: its line ending and what follows stay with the rest.
    const run = child as LiteralRun, split = rawToDisplay(run, cut)!
    if (begin < split) children.push(moved(sliceRun(run, begin, split)))
    rest.push(moved(sliceRun(run, split, run.text.length)))
  }
  if (plan.absorb) children.push(...inlineNodes(plan.absorb).map(moved))
  const node = blockNode(plan.kind, plan.blockFrom, plan.contentFrom, (plan.absorb?.range.to ?? cut) + delta, children, plan.revision)
  // A block the parser left ambiguous or holding comments only allows literal edits until it parses again.
  const literalOnly = E.capabilities?.length === 1 && E.capabilities[0] === 'replace'
  if (literalOnly) node.capabilities = ['replace']
  const trivia = (E.trivia ?? []).filter(item => item.from >= to).map(shift)
  if (trivia.length) node.trivia = trivia
  if (plan.cut === undefined) return [node]
  const kept = joinRuns(rest)
  const after: EditableNode = { kind: 'editable', range: shift({ from: cut, to: E.range.to }), text: displayText(kept), children: kept, structuralRevision: plan.revision }
  if (literalOnly) after.capabilities = ['replace']
  return [node, after]
}

/** The line ending between two list items is shown as a space, as the parser projects it; a blank line is a separator. */
function separatorNode(range: ByteRange, item: boolean, revision: number): ProjectionNode {
  if (!item) return { kind: 'opaque', range, reason: 'paragraph_separator' }
  return { kind: 'editable', range, text: ' ', structuralRevision: revision,
    children: [{ kind: 'text', range, text: ' ', maps: [{ kind: 'space', range: { ...range }, display: { from: 0, to: 1 } }], marks: [] }] }
}

/**
 * The blocks with what Typst or byte offsets cannot hold handled, and blocks left empty dropped.
 * Undefined when a lone surrogate refuses the paste; an empty list means nothing is left to paste.
 */
export function cleanPaste(blocks: PastedBlock[]): PastedBlock[] | undefined {
  try {
    return blocks.map(block => ({ ...block, content: clean(block.content) })).filter(block => block.content.length)
  } catch (error) {
    if (error instanceof Refused) return undefined
    throw error
  }
}
/**
 * Text Typst or byte offsets cannot hold: a character that ends a line becomes a break, other C0
 * controls go, and a lone surrogate in text or a link target refuses the paste.
 */
function clean(runs: InlineRun[]): InlineRun[] {
  const result: InlineRun[] = []
  for (const run of runs) {
    if (run.kind === 'break') { result.push(run); continue }
    if (run.kind === 'text') {
      if (LONE_SURROGATE.test(run.text)) throw new Refused()
      run.text.replace(CONTROLS, '').split(LINE_ENDS).forEach((piece, index) => {
        if (index) result.push({ kind: 'break' })
        if (piece) result.push({ kind: 'text', text: piece })
      })
      continue
    }
    if (run.kind === 'link' && LONE_SURROGATE.test(run.href)) throw new Refused()
    const children = clean(run.children)
    if (children.length) result.push({ ...run, children })
  }
  return result
}
function textOf(runs: InlineRun[]): string {
  return runs.map(run => run.kind === 'text' ? run.text : run.kind === 'break' ? '\n' : textOf(run.children)).join('')
}
/** The runs' text without marks, or undefined when they hold a break. */
function plainText(runs: InlineRun[]): string | undefined {
  let text = ''
  for (const run of runs) {
    if (run.kind === 'break') return undefined
    const value = run.kind === 'text' ? run.text : plainText(run.children)
    if (value === undefined) return undefined
    text += value
  }
  return text
}
