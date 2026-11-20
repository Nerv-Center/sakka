import { paragraphEdit } from './paragraph-edit'
import { unstyleEdits } from './block-unstyle'
import { closeTransaction, emptyBlockAt, intoOpened, openBlock, openProjection } from './paragraph-opening'
import { moveMedia, moveProjectionOffsets } from './projection-offsets'
import { editMapper, flattenTables, isTable } from './table-projection'
import type { AppliedTransaction, DocumentTransaction, EditRejected, RawSelection, SourceSnapshot } from './document-types'
import type { ByteRange, EditableNode, InlineMark, InlineNode, LiteralMap, LiteralRun, NeedsParse, Projection, ProjectionCapability, RawEdit, VisualIntent } from './types'
import { createCoordinates } from './source-coordinates'
import { MAX_BODY_BYTES } from './source-session'

const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true })
const defaultCapabilities: ProjectionCapability[] = ['replace', 'paragraph', 'break', 'heading', 'inlineMark', 'link']
const same = (a: ByteRange, b: ByteRange) => a.from === b.from && a.to === b.to
const size = (text: string) => encoder.encode(text).length
const point = (from: number): ByteRange => ({ from, to: from })
const caret = (at: number): RawSelection => ({ anchor: at, head: at, affinity: 'after' })

/** Expand compact parser runs only when an adapter needs their explicit maps. */
export function inlineNodes(node: EditableNode): InlineNode[] {
  if (node.children?.length) return breakCarets(node)
  if (node.role === 'rule') return []
  const range = node.contentRange ?? node.range
  return [{ kind: 'text', range, text: node.text, maps: [{ kind: 'identity', range, display: { from: 0, to: node.text.length } }], marks: [] }]
}
/** Content boundaries are outside inline wrappers; consecutive bare breaks also prove a caret. */
function breakCarets(node: EditableNode): InlineNode[] {
  const children = node.children!, content = node.contentRange ?? node.range
  if (!children.some(child => child.kind === 'break')) return children
  const empty = (at: number): LiteralRun => ({ kind: 'text', text: '', range: point(at), maps: [{ kind: 'identity', range: point(at), display: point(0) }], marks: [] })
  const contiguous = children[0]!.range.from === content.from && children.at(-1)!.range.to === content.to
    && children.every((child, index) => index === 0 || children[index-1]!.range.to === child.range.from)
  const result: InlineNode[] = []
  if (children[0]?.kind === 'break') result.push(empty(content.from))
  for (const [index, child] of children.entries()) {
    result.push(child)
    if (contiguous && child.kind === 'break' && children[index+1]?.kind === 'break') result.push(empty(child.range.to))
  }
  if (children.at(-1)?.kind === 'break') result.push(empty(content.to))
  return result
}
/** Capabilities concern proved source boundaries, never arbitrary rendered HTML. */
export function capabilities(node: EditableNode): readonly ProjectionCapability[] {
  return node.capabilities ?? defaultCapabilities
}
/** Resolve a checked display boundary in one run to its exact raw UTF-8 byte. */
export function displayToRaw(run: LiteralRun, display: number): number | undefined {
  if (!scalarBoundary(run.text, display)) return undefined
  for (const map of run.maps) {
    if (display === map.display.from) return map.range.from
    if (display === map.display.to) return map.range.to
    if (display > map.display.from && display < map.display.to && map.kind === 'identity') {
      return map.range.from + size(run.text.slice(map.display.from, display))
    }
  }
  return undefined
}
/** Resolve only exact raw boundaries; escape and CRLF interiors have no caret. */
export function rawToDisplay(run: LiteralRun, raw: number): number | undefined {
  for (const map of run.maps) {
    if (raw === map.range.from) return map.display.from
    if (raw === map.range.to) return map.display.to
    if (raw > map.range.from && raw < map.range.to && map.kind === 'identity') {
      const content = encoder.encode(run.text.slice(map.display.from, map.display.to))
      const offset = raw - map.range.from
      if (!byteBoundary(content, offset)) return undefined
      return map.display.from + decoder.decode(content.subarray(0, offset)).length
    }
  }
  return undefined
}

/** Plan the smallest guarded source patches; this never mutates the source owner. */
export function planVisualEdit(projection: Projection, intent: VisualIntent, session: SourceSnapshot): DocumentTransaction | EditRejected {
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision: session.revision, code })
  if (projection.revision !== session.revision) return reject('stale_revision')
  if (projection.mode !== 'visual') return reject('unsupported_edit')
  if (projection.nodes.some(isTable)) return planVisualEdit(flattenTables(projection).projection, intent, session)
  const node = projection.nodes.find((node): node is EditableNode => node.kind === 'editable' && same(node.range, intent.nodeRange))
  if (!node) return reject('unsupported_edit')
  if (intent.kind !== 'replace' && intent.kind !== 'paragraph' && node.structuralRevision !== undefined && node.structuralRevision !== projection.revision) return reject('stale_revision')
  if (!capabilities(node).includes(intent.kind as ProjectionCapability)) return reject('unsupported_edit')
  // Text typed into an empty block where no paragraph starts, such as the end of a body holding only
  // an import, opens its paragraph with the breaks that are missing before it.
  const opened = intent.kind === 'replace' && intent.text ? openBlock(projection, session, node) : undefined
  if (opened) {
    const into = (range: ByteRange): ByteRange => ({ from: intoOpened(opened, range.from), to: intoOpened(opened, range.to) })
    const planned = planVisualEdit(opened.projection, { ...intent, nodeRange: into(intent.nodeRange), selection: { ...intent.selection, runRange: into(intent.selection.runRange) } }, opened.snapshot)
    if ('kind' in planned) return reject(planned.code)
    return closeTransaction(opened, planned) ?? reject('unsupported_edit')
  }
  const run = inlineNodes(node).find((run): run is LiteralRun => run.kind === 'text' && same(run.range, intent.selection.runRange))
  if (!run) return reject('unsupported_edit')
  const raw = encoder.encode(session.document.body)
  if (raw.length !== projection.byteLength || !verifyRun(run, raw)) return reject('source_mismatch')
  const anchor = displayToRaw(run, intent.selection.anchor), head = displayToRaw(run, intent.selection.head)
  if (anchor === undefined || head === undefined || !byteBoundary(raw, anchor) || !byteBoundary(raw, head)) return reject('invalid_boundary')
  const from = Math.min(anchor, head), to = Math.max(anchor, head)
  const displayFrom = Math.min(intent.selection.anchor, intent.selection.head), displayTo = Math.max(intent.selection.anchor, intent.selection.head)
  const expected = decoder.decode(raw.subarray(from, to))
  const selection: RawSelection = { anchor, head, affinity: intent.selection.affinity }
  const transaction = (edits: RawEdit[], selectionAfter?: RawSelection): DocumentTransaction | EditRejected => {
    if (raw.length + edits.reduce((sum, edit) => sum + size(edit.insert) - edit.range.to + edit.range.from, 0) > MAX_BODY_BYTES) return reject('limit')
    return { baseRevision: session.revision, origin: 'visual', edits, selection, ...(selectionAfter ? { selectionAfter } : {}),
      historyGroup: intent.historyGroup ?? `visual:${intent.kind}:${node.range.from}` }
  }
  const edit = (range: ByteRange, insert: string): RawEdit => ({ range, expected: decoder.decode(raw.subarray(range.from, range.to)), insert })
  if (intent.kind === 'replace') {
    if (!wellFormed(intent.text)) return reject('invalid_boundary')
    const code = run.marks.some(mark => mark.kind === 'code')
    // An edit can expose a retained neighbour to a new context (a star leaving a word,
    // a marker reaching line start). One identity-spelled scalar on each side joins the
    // edit when its new context needs an escape. An escaped space whose old context
    // forced the escape (a trailing space) joins when the edit makes the escape
    // unnecessary; other existing escapes are never rewritten.
    let start = displayFrom, end = displayTo, value = intent.text, typed = 0, escapeAll = false
    const context = (from: number, to: number): LiteralContext => literalContext(raw, from, to, node)
    if (!code) {
      const previous = scalarBefore(run.text, start), following = scalarAfter(run.text, end)
      const forcedLeft = forcedSpaceEscape(run, raw, node, previous, start), forcedRight = forcedSpaceEscape(run, raw, node, end, following)
      const left = identitySpan(run, previous, start) || forcedLeft ? previous : start, right = identitySpan(run, end, following) || forcedRight ? following : end
      const prefix = run.text.slice(left, start), suffix = run.text.slice(end, right), middle = prefix.length + value.length
      const outerFrom = displayToRaw(run, left), outerTo = displayToRaw(run, right)
      if (outerFrom === undefined || outerTo === undefined) return reject('invalid_boundary')
      const whole = encodeLiteral(prefix + value + suffix, context(outerFrom, outerTo), false)
      const respelled = (from: number, to: number) => from < to && !!whole?.maps.some(map => map.kind !== 'identity' && map.display.from < to && map.display.to > from)
      // A deletion joins retained scalars into new syntax (`--`, `-5`, `(-`, `...`): punctuation
      // on either side of the joint is escaped so the retained text keeps its display.
      const deletion = !value && start < end
      const joinLeft = deletion && jointPunctuation(prefix), joinRight = deletion && jointPunctuation(suffix)
      escapeAll = joinLeft || joinRight
      const around = context(outerFrom, outerTo)
      const widenLeft = forcedLeft ? !!releasedSpace(raw, node, run, previous, start, '', value + suffix, around) : joinLeft || respelled(0, prefix.length)
      const widenRight = forcedRight ? !!releasedSpace(raw, node, run, end, following, prefix + value, '', around) : joinRight || respelled(middle, middle + suffix.length)
      if (widenLeft) { typed = prefix.length; value = prefix + value; start = left }
      if (widenRight) { value += suffix; end = right }
    }
    const rawFrom = displayToRaw(run, start), rawTo = displayToRaw(run, end)
    if (rawFrom === undefined || rawTo === undefined) return reject('invalid_boundary')
    const encoded = encodeLiteral(value, context(rawFrom, rawTo), code, escapeAll)
    if (!encoded) return reject('unsupported_edit')
    const typedEnd = typed + intent.text.length
    const offset = typedEnd ? displayToRaw({ kind: 'text', text: value, range: point(0), maps: encoded.maps, marks: [] }, typedEnd) : 0
    if (offset === undefined) return reject('invalid_boundary')
    let caretAt = rawFrom + offset
    const planned = [edit({ from: rawFrom, to: rawTo }, encoded.raw)]
    // Raw code text has no escapes; its backtick keeps it off a line start.
    const guarded = code ? { edits: planned, period: undefined } : guardEnumMarker(raw, planned, node)
    if (guarded.period !== undefined && guarded.period < caretAt) caretAt++
    return transaction([joinEdits(raw, guarded.edits)], caret(caretAt))
  }
  if (intent.kind === 'paragraph') {
    const split = paragraphEdit(node, intent, session.document.body)
    return split ? transaction([split.edit], caret(split.caret)) : reject('unsupported_edit')
  }
  if (intent.kind === 'break') {
    if (run.marks.some(mark => mark.kind === 'code')) return reject('unsupported_edit')
    const separator = createCoordinates(session.document.body).paragraphSeparator(from)
    if (typeof separator !== 'string') return reject('invalid_boundary')
    const insert = '#linebreak()'
    // A typed space that ended the paragraph is written plainly once the break follows it.
    const plain = releasedSpaceBefore(raw, node, run, from, insert)
    const linebreak: RawEdit = { range: { from, to }, expected, insert }
    if (!plain) return transaction([linebreak], caret(from + size(insert)))
    const shrink = plain.range.to - plain.range.from - size(plain.spelling)
    return transaction([edit(plain.range, plain.spelling), linebreak], caret(from + size(insert) - shrink))
  }
  if (intent.kind === 'heading') {
    if (node.role !== undefined && node.role !== 'heading') return reject('unsupported_edit')
    if (intent.level === 0 && node.role === 'heading') {
      const unstyled = unstyleEdits(session.document.body, node)
      return unstyled ? transaction(unstyled) : reject('unsupported_edit')
    }
    const prefix = node.prefixRange ?? point(node.range.from)
    const original = decoder.decode(raw.subarray(prefix.from, prefix.to))
    const whitespace = node.role === 'heading' ? original.slice(node.level) : ' '
    const insert = intent.level === 0 ? '' : '='.repeat(intent.level) + whitespace
    return transaction([edit(prefix, insert)])
  }
  if (intent.kind === 'inlineMark') {
    if (from === to) return reject('unsupported_edit')
    const delimiter = { strong: '*', emphasis: '_', code: '`' }[intent.mark]
    const existing = run.marks.find(mark => mark.kind === intent.mark)
    if (intent.action === 'remove') {
      if (!existing || existing.contentRange.from !== from || existing.contentRange.to !== to) return reject('unsupported_edit')
      const opening = edit({ from: existing.range.from, to: from }, ''), closing = edit({ from: to, to: existing.range.to }, '')
      if (opening.expected !== delimiter || closing.expected !== delimiter) return reject('unsupported_edit')
      // Removing the delimiters joins the text around each of them: retained punctuation next
      // to a joint is escaped, as after a deletion. Code text is re-encoded whole.
      const outer = [existing.range.from - 1, existing.range.to], inner = intent.mark === 'code' ? [] : [from, to - 1]
      const escapes = [...new Set([...outer, ...inner])].filter(at => jointByte(raw, node, at))
        .map(at => edit({ from: at, to: at + 1 }, '\\' + String.fromCharCode(raw[at]!)))
      let delimiters = [opening, closing]
      // Unwrapped text keeps the display it had as code, judged against the source outside the backticks.
      if (intent.mark === 'code') {
        const encoded = encodeLiteral(run.text.slice(displayFrom, displayTo), literalContext(raw, existing.range.from, existing.range.to, node), false, true)
        if (!encoded) return reject('unsupported_edit')
        if (encoded.raw !== expected) delimiters = [edit(existing.range, encoded.raw)]
      }
      const planned = joinContiguous(raw, [...delimiters, ...escapes].sort((a, b) => a.range.from - b.range.from))
      return transaction(joinContiguous(raw, guardEnumMarker(raw, planned, node).edits))
    }
    if (existing || run.marks.some(mark => mark.kind === 'code')) return reject('unsupported_edit')
    if (intent.mark === 'code') {
      const value = run.text.slice(displayFrom, displayTo)
      if (value.includes('`') || value.includes('\n') || value.includes('\r')) return reject('unsupported_edit')
      if (value !== expected) return transaction([edit({ from, to }, '`' + value + '`')])
    } else if (inWord(raw, from, from) || inWord(raw, to, to)) return reject('unsupported_edit')
    return transaction([edit(point(from), delimiter), edit(point(to), delimiter)])
  }
  if (intent.kind === 'link') {
    if (from === to || !safeHref(intent.href) || run.marks.some(mark => mark.kind === 'code' || mark.kind === 'link')) return reject('unsupported_edit')
    return transaction([edit(point(from), `#link(${JSON.stringify(intent.href)})[`), edit(point(to), ']')])
  }
  return reject('unsupported_edit')
}

/** Advance only a verified, single-run literal edit while the worker validates it. */
export function advanceLiteralProjection(projection: Projection, change: AppliedTransaction): Projection | NeedsParse {
  const needsParse: NeedsParse = { kind: 'needsParse', revision: change.revision }
  if (projection.mode !== 'visual' || change.beforeRevision !== projection.revision) return needsParse
  if (projection.nodes.some(isTable)) {
    const flat = flattenTables(projection), next = advanceLiteralProjection(flat.projection, change)
    return 'kind' in next ? next : flat.restore(next, change.edits) ?? needsParse
  }
  if (change.edits.length === 0) return { ...projection, revision: change.revision }
  if (change.origin !== 'visual' || change.edits.length !== 1) return needsParse
  const edit = change.edits[0]!
  // Text typed into an empty block where no paragraph starts writes the missing paragraph breaks
  // around it: the block moves between them and the text is advanced as typed into it there.
  const lead = /^(?:\r\n|\n|\r)+/.exec(edit.insert)?.[0] ?? ''
  const trail = /(?:\r\n|\n|\r)+$/.exec(edit.insert.slice(lead.length))?.[0] ?? ''
  if (lead || trail) {
    const block = edit.range.from === edit.range.to ? emptyBlockAt(projection, edit.range.from) : undefined
    if (!block) return needsParse
    const at = edit.range.from + size(lead), text = edit.insert.slice(lead.length, edit.insert.length - trail.length)
    return advanceLiteralProjection(openProjection(projection, block, lead, trail), { ...change, edits: [{ range: point(at), expected: '', insert: text }] })
  }
  const candidates: { node: EditableNode; run: LiteralRun; from: number; to: number }[] = []
  for (const node of projection.nodes) {
    if (node.kind !== 'editable' || !capabilities(node).includes('replace')) continue
    for (const run of inlineNodes(node)) {
      if (run.kind !== 'text' || edit.range.from < run.range.from || edit.range.to > run.range.to) continue
      const from = rawToDisplay(run, edit.range.from), to = rawToDisplay(run, edit.range.to)
      if (from !== undefined && to !== undefined) candidates.push({ node, run, from, to })
    }
  }
  if (candidates.length !== 1) return needsParse
  const target = candidates[0]!
  const inCode = target.run.marks.some(mark => mark.kind === 'code')
  const inserted = decodeEncoded(edit.insert, inCode)
  if (inserted === undefined) return needsParse
  const raw = encoder.encode(change.document.body)
  const context = literalContext(raw, edit.range.from, edit.range.from + size(edit.insert), target.node)
  // Either spelling displays the inserted text: escaping every punctuation mark only adds escapes.
  const encoded = [false, true].map(all => encodeLiteral(inserted, context, inCode, all)).find(result => result?.raw === edit.insert)
  if (!encoded) return needsParse
  const delta = size(edit.insert) - (edit.range.to - edit.range.from)
  if (raw.length !== projection.byteLength + delta || !byteBoundary(raw, edit.range.from) || !byteBoundary(raw, edit.range.from + size(edit.insert))
    || decoder.decode(raw.subarray(edit.range.from, edit.range.from + size(edit.insert))) !== edit.insert) return needsParse
  const shift = (range: ByteRange, contains = false): ByteRange => {
    if (range.to <= edit.range.from && !contains) return { ...range }
    if (range.from >= edit.range.to && !contains) return { from: range.from + delta, to: range.to + delta }
    return { from: range.from, to: range.to + delta }
  }
  const shiftMark = (mark: InlineMark): InlineMark => {
    const contains = target.run.marks.some(own => own.kind === mark.kind && same(own.range, mark.range))
    return { ...mark, range: shift(mark.range, contains), contentRange: shift(mark.contentRange, contains) }
  }
  const displayDelta = inserted.length - (target.to - target.from)
  const replacement: LiteralRun = { ...target.run, range: shift(target.run.range, true),
    text: target.run.text.slice(0, target.from) + inserted + target.run.text.slice(target.to), marks: target.run.marks.map(shiftMark),
    maps: compactMaps([
      ...sliceMaps(target.run, 0, target.from),
      ...encoded.maps.map(map => ({ ...map, range: { from: map.range.from + edit.range.from, to: map.range.to + edit.range.from },
        display: { from: map.display.from + target.from, to: map.display.to + target.from } })),
      ...sliceMaps(target.run, target.to, target.run.text.length).map(map => ({ ...map,
        range: { from: map.range.from + delta, to: map.range.to + delta }, display: { from: map.display.from + displayDelta, to: map.display.to + displayDelta } })),
    ]) }
  if (!replacement.maps.length) replacement.maps.push({ kind: 'identity', range: replacement.range, display: point(0) })
  const nodes = projection.nodes.map(node => {
    if (node.kind !== 'editable') return { ...node, range: shift(node.range) }
    const active = node === target.node
    const children = inlineNodes(node).map(run => {
      if (active && run.kind === 'text' && same(run.range, target.run.range)) return replacement
      if (run.kind !== 'text') return { ...run, range: shift(run.range) }
      return { ...run, range: shift(run.range), marks: run.marks.map(shiftMark), maps: run.maps.map(map => ({ ...map, range: shift(map.range) })) }
    })
    const result: EditableNode = { ...node, range: shift(node.range, active), text: displayText(children) }
    if (node.contentRange) result.contentRange = shift(node.contentRange, active)
    if (node.prefixRange) result.prefixRange = shift(node.prefixRange)
    if (node.trivia) result.trivia = node.trivia.map(range => shift(range))
    if (node.media) result.media = moveMedia(node.media, node.range.from >= edit.range.to ? delta : 0)
    if (active) result.structuralRevision = node.structuralRevision ?? projection.revision
    if (children.length === 1 && children[0]?.kind === 'text' && children[0].marks.length === 0 && children[0].maps.length === 1
      && children[0].maps[0]?.kind === 'identity' && same(children[0].range, result.contentRange ?? result.range)) delete result.children
    else result.children = children
    return result
  })
  return { ...projection, revision: change.revision, byteLength: raw.length, nodes,
    ...moveProjectionOffsets(projection, editMapper(change.edits).point),
    diagnostics: projection.diagnostics.map(diagnostic => ({ ...diagnostic, range: shift(diagnostic.range) })) }
}

export function displayText(nodes: InlineNode[]): string {
  return nodes.map(node => node.kind === 'text' ? node.text : node.kind === 'break' ? '\n' : '\ufffc').join('')
}
export function sliceMaps(run: LiteralRun, from: number, to: number): LiteralMap[] {
  if (from === to) return []
  return run.maps.flatMap(map => {
    const start = Math.max(map.display.from, from), end = Math.min(map.display.to, to)
    if (start >= end) return []
    const rawFrom = displayToRaw(run, start), rawTo = displayToRaw(run, end)
    if (rawFrom === undefined || rawTo === undefined) return []
    return [{ kind: map.kind, range: { from: rawFrom, to: rawTo }, display: { from: start, to: end } }]
  })
}
export function compactMaps(maps: LiteralMap[]): LiteralMap[] {
  const result: LiteralMap[] = []
  for (const map of maps) {
    const prior = result.at(-1)
    if (prior?.kind === 'identity' && map.kind === 'identity' && prior.range.to === map.range.from && prior.display.to === map.display.from) {
      prior.range.to = map.range.to; prior.display.to = map.display.to
    } else result.push(structuredClone(map))
  }
  return result
}
export function verifyRun(run: LiteralRun, body: Uint8Array): boolean {
  let raw = run.range.from, display = 0
  if (!wellFormed(run.text) || !byteBoundary(body, raw) || !byteBoundary(body, run.range.to) || !run.maps.length) return false
  for (const map of run.maps) {
    if (map.range.from !== raw || map.display.from !== display || map.range.to < raw || map.display.to < display
      || !byteBoundary(body, map.range.to) || !scalarBoundary(run.text, map.display.to)) return false
    const source = decoder.decode(body.subarray(map.range.from, map.range.to))
    const visible = run.text.slice(map.display.from, map.display.to)
    if (map.kind === 'identity' ? source !== visible : map.kind === 'space' ? visible !== ' ' || !source.length || source.trim() !== ''
      : decodeEscape(source) !== visible) return false
    raw = map.range.to; display = map.display.to
  }
  return raw === run.range.to && display === run.text.length
}
/**
 * The raw source next to an encoded literal, as Typst's lexer sees it: `before` ends where
 * the value begins and stays on its line, `after` starts where the value ends, and
 * `lineStart` says whether the value begins a Typst line (`lineStartAt` at its first byte).
 */
export type LiteralContext = { before: string; after: string; lineStart: boolean }

/**
 * Encode known display text with exact maps. A scalar is escaped only where the Typst
 * markup lexer would read it as syntax next to its neighbours: always for
 * `\ # $ [ ] < @ ~` and the backtick, `*` and `_` outside a word, `/` before `/` or
 * next to a raw `*` around the text, `-` before `?`, and markers, digit periods and
 * whitespace at a line start. Typed quotes and the `...`, `--` and `---` shorthands stay
 * as typed. `escapeAll` escapes every ASCII punctuation mark, for text the user did not
 * type that must keep its display.
 */
export function encodeLiteral(text: string, context: LiteralContext, code: boolean, escapeAll = false): { raw: string; maps: LiteralMap[] } | undefined {
  if (!wellFormed(text) || text.includes('\n') || text.includes('\r') || (code && text.includes('`'))) return undefined
  let raw = '', display = 0, rawBytes = 0
  const maps: LiteralMap[] = []
  const characters = [...text], after = context.after ? String.fromCodePoint(context.after.codePointAt(0)!) : ''
  const before = lastScalar(context.before)
  // Only ASCII digits since the line start: a period here would end an enum marker.
  let digits = context.lineStart
  for (let index = 0; index < characters.length; index++) {
    const value = characters[index]!, previous = index ? characters[index-1]! : before, next = characters[index+1] ?? after
    const last = index === characters.length - 1
    const source = code ? value : spell(value, previous, next, context.lineStart && index === 0, digits && index > 0, index === 0, last, escapeAll)
    digits &&= asciiDigit(value)
    const from = rawBytes, kind = source === value ? 'identity' : 'escape'
    // Escapes are ASCII; one code point's UTF-8 length follows from its value.
    const cp = value.codePointAt(0)!
    raw += source; rawBytes += source !== value ? source.length : cp < 0x80 ? 1 : cp < 0x800 ? 2 : cp < 0x10000 ? 3 : 4
    const prior = maps.at(-1)
    if (kind === 'identity' && prior?.kind === 'identity') { prior.range.to = rawBytes; prior.display.to += value.length }
    else maps.push({ kind, range: { from, to: rawBytes }, display: { from: display, to: display + value.length } })
    display += value.length
  }
  return { raw, maps }
}
/** The raw spelling of one display scalar in markup, given its neighbours. */
function spell(value: string, previous: string, next: string, lineStart: boolean, afterDigits: boolean, first: boolean, last: boolean, escapeAll: boolean): string {
  const blank = (scalar: string) => scalar !== '' && scalar.trim() === ''
  if (blank(value)) {
    // A literal space joins neighbouring source whitespace or a line break and would not display.
    const literal = value === ' ' && !lineStart && !blank(previous) && !(last && blank(next))
    return literal ? value : `\\u{${value.codePointAt(0)!.toString(16)}}`
  }
  const escaped = '\\' + value
  if (escapeAll && asciiPunctuation(value) || '\\#$[]<@~`'.includes(value)) return escaped
  if (value === '*' || value === '_') return wordy(previous) && wordy(next) ? value : escaped
  if (lineStart && '=-+/'.includes(value)) return escaped
  if (value === '.' && afterDigits) return escaped
  // A `*` inside the text is escaped by its own rule; a raw one next to it would write `/*` or `*/`.
  if (value === '/' && (next === '/' || last && next === '*' || first && previous === '*') || value === '-' && next === '?') return escaped
  return value
}
/** Typst's `in_word` test: letters and numbers, except scripts written without spaces. */
export function wordy(char: string): boolean {
  return /[\p{Alphabetic}\p{N}]/u.test(char) && !/[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]/u.test(char)
}
/**
 * Whether a `*` or `_` between `before`, the scalar before it, and `after`, the text after it, is
 * text to Typst, not a delimiter: both neighbours are word characters.
 */
export function markerInWord(before: string, after: string): boolean {
  return wordy(before) && wordy(after ? String.fromCodePoint(after.codePointAt(0)!) : '')
}
/**
 * Whether the scalar ending at raw byte `before` and the one starting at `after` are both
 * word characters, so a `*` or `_` written between them is text to Typst, not a delimiter.
 */
export function inWord(raw: Uint8Array, before: number, after: number): boolean {
  return wordy(rawScalarBefore(raw, before)) && wordy(rawScalarAt(raw, after))
}
/** The scalar ending at raw byte `at`, or '' at the start of the body. */
function rawScalarBefore(raw: Uint8Array, at: number): string {
  if (at <= 0) return ''
  let start = at - 1
  while (start > 0 && (raw[start]! & 0xc0) === 0x80) start--
  return decoder.decode(raw.subarray(start, at))
}
/** The scalar starting at raw byte `at`, or '' at the end of the body. */
function rawScalarAt(raw: Uint8Array, at: number): string {
  if (at >= raw.length) return ''
  let end = at + 1
  while (end < raw.length && (raw[end]! & 0xc0) === 0x80) end++
  return decoder.decode(raw.subarray(at, end))
}
/**
 * Whether raw byte `at` starts a Typst line for markers: the node's content start, after
 * only spaces and tabs since a line break, or right after a content block's `[`.
 */
export function lineStartAt(body: string, at: number, node: EditableNode): boolean {
  return lineStartBytes(encoder.encode(body), at, node)
}
export function lineStartBytes(raw: Uint8Array, at: number, node?: EditableNode): boolean {
  return lineStartIn(index => raw[index], at, node?.contentRange?.from === at)
}
function lineStartIn(byte: (index: number) => number | undefined, at: number, contentStart: boolean): boolean {
  if (contentStart) return true
  let index = at - 1
  while (index >= 0 && (byte(index) === 32 || byte(index) === 9)) index--
  return index < 0 || byte(index) === 10 || byte(index) === 13 || byte(index) === 91
}
/** The raw context of a literal written over raw bytes [from, to). */
export function literalContext(raw: Uint8Array, from: number, to: number, node?: EditableNode): LiteralContext {
  let start = from
  while (start > 0 && from - start < 32 && raw[start-1] !== 10 && raw[start-1] !== 13) start--
  while (start < from && (raw[start]! & 0xc0) === 0x80) start++
  let end = Math.min(raw.length, to + 4)
  while (end > to && end < raw.length && (raw[end]! & 0xc0) === 0x80) end--
  return { before: decoder.decode(raw.subarray(start, from)), after: decoder.decode(raw.subarray(to, end)), lineStart: lineStartBytes(raw, from, node) }
}
/**
 * A period the edits leave ending an enum marker (digits from a line start, `.`, then a
 * space, tab, line end or the body end) is written `\.` when an edit touches the digits,
 * the period or the line start. Returns the edits with that escape, and the period's byte
 * in the edited body before the escape, or the edits unchanged.
 */
export function guardEnumMarker(raw: Uint8Array, edits: RawEdit[], node?: EditableNode): { edits: RawEdit[]; period?: number } {
  const inserts = edits.map(edit => encoder.encode(edit.insert))
  const starts: number[] = [], shifts: number[] = []
  let shift = 0
  for (const [index, edit] of edits.entries()) { starts.push(edit.range.from + shift); shifts.push(shift); shift += inserts[index]!.length - edit.range.to + edit.range.from }
  // The edited body, read one byte at a time without building it.
  const byte = (at: number): number | undefined => {
    if (at < 0) return undefined
    for (let index = 0; index < edits.length; index++) {
      if (at < starts[index]!) return raw[at - shifts[index]!]
      if (at < starts[index]! + inserts[index]!.length) return inserts[index]![at - starts[index]!]
    }
    return raw[at - shift]
  }
  const digit = (value: number | undefined) => value !== undefined && value >= 48 && value <= 57
  const content = node?.contentRange?.from
  const contentFrom = content === undefined ? -1 : content + edits.reduce((sum, edit, index) => edit.range.from < content ? sum + inserts[index]!.length - edit.range.to + edit.range.from : sum, 0)
  for (let index = 0; index < edits.length; index++) {
    for (const probe of [starts[index]!, starts[index]! + inserts[index]!.length]) {
      let line = probe
      while (line > 0 && probe - line < 64 && (digit(byte(line - 1)) || byte(line - 1) === 46)) line--
      let period = line
      while (digit(byte(period))) period++
      const after = byte(period + 1)
      if (period === line || byte(period) !== 46 || probe > period + 1 || !(after === undefined || after === 32 || after === 9 || after === 10 || after === 13)) continue
      if (!lineStartIn(byte, line, line === contentFrom)) continue
      const owner = edits.findIndex((_, at) => period >= starts[at]! && period < starts[at]! + inserts[at]!.length)
      const result = edits.map(edit => ({ ...edit, range: { ...edit.range } }))
      if (owner >= 0) {
        const bytes = inserts[owner]!, offset = period - starts[owner]!
        result[owner]!.insert = decoder.decode(bytes.subarray(0, offset)) + '\\.' + decoder.decode(bytes.subarray(offset + 1))
      } else {
        const following = starts.findIndex(start => start > period)
        const old = period - (following < 0 ? shift : shifts[following]!)
        result.splice(following < 0 ? result.length : following, 0, { range: { from: old, to: old + 1 }, expected: '.', insert: '\\.' })
      }
      return { edits: result, period }
    }
  }
  return { edits }
}
/** Join sorted edits that touch into one edit each. */
export function joinContiguous(raw: Uint8Array, edits: RawEdit[]): RawEdit[] {
  const result: RawEdit[] = []
  for (const edit of edits) {
    const prior = result.at(-1)
    if (prior && prior.range.to === edit.range.from) result[result.length - 1] = joinEdits(raw, [prior, edit])
    else result.push(edit)
  }
  return result
}
/**
 * Whether the retained byte at `at` is ASCII punctuation spelled as itself in one of the
 * node's runs, so a joint next to it must escape it. Quotes stay as typed: they never
 * join a neighbour into a shorthand, and an escape would straighten them.
 */
export function jointByte(raw: Uint8Array, node: EditableNode, at: number): boolean {
  if (at < 0 || at >= raw.length || !jointPunctuation(String.fromCharCode(raw[at]!))) return false
  return inlineNodes(node).some(run => run.kind === 'text' && run.maps.some(map => map.kind === 'identity' && map.range.from <= at && at < map.range.to))
}
function jointPunctuation(value: string): boolean {
  return asciiPunctuation(value) && value !== "'" && value !== '"'
}
/** Join sorted edits into one edit over the source between them. */
export function joinEdits(raw: Uint8Array, edits: RawEdit[]): RawEdit {
  let insert = ''
  for (const [index, edit] of edits.entries()) {
    if (index) insert += decoder.decode(raw.subarray(edits[index-1]!.range.to, edit.range.from))
    insert += edit.insert
  }
  const range = { from: edits[0]!.range.from, to: edits.at(-1)!.range.to }
  return { range, expected: decoder.decode(raw.subarray(range.from, range.to)), insert }
}
function asciiDigit(value: string): boolean {
  return value >= '0' && value <= '9' && value.length === 1
}
function asciiPunctuation(value: string): boolean {
  const code = value.charCodeAt(0)
  return value.length === 1 && code >= 33 && code <= 126 && !((code >= 48 && code <= 57) || (code >= 65 && code <= 90) || (code >= 97 && code <= 122))
}
export function lastScalar(text: string): string {
  if (!text) return ''
  const code = text.charCodeAt(text.length - 1)
  return code >= 0xdc00 && code <= 0xdfff && text.length >= 2 ? text.slice(-2) : text.slice(-1)
}
function scalarBefore(text: string, at: number): number {
  if (at <= 0) return 0
  const code = text.charCodeAt(at-1)
  return code >= 0xdc00 && code <= 0xdfff && at >= 2 && text.charCodeAt(at-2) >= 0xd800 && text.charCodeAt(at-2) <= 0xdbff ? at-2 : at-1
}
function scalarAfter(text: string, at: number): number {
  if (at >= text.length) return at
  return String.fromCodePoint(text.codePointAt(at)!).length + at
}
/** Whether display range [from, to) lies inside one identity map, so its raw bytes are the text. */
function identitySpan(run: LiteralRun, from: number, to: number): boolean {
  return from < to && run.maps.some(map => map.kind === 'identity' && map.display.from <= from && to <= map.display.to)
}
/**
 * Whether display range [from, to) is one escaped whitespace scalar that its current raw
 * neighbours force to be escaped, such as a space ending a paragraph. Such an escape
 * describes its context, not the author's choice, and is respelled once the context changes.
 */
function forcedSpaceEscape(run: LiteralRun, raw: Uint8Array, node: EditableNode, from: number, to: number): boolean {
  const text = run.text.slice(from, to)
  if (from >= to || text.trim() !== '') return false
  const map = run.maps.find(map => map.kind === 'escape' && map.display.from === from && map.display.to === to)
  if (!map) return false
  const alone = encodeLiteral(text, literalContext(raw, map.range.from, map.range.to, node), false)
  return alone?.maps[0]?.kind === 'escape'
}
/** Retained source bytes written again as `spelling`, which a map of `kind` shows. */
export type Respelling = { range: ByteRange; spelling: string; kind: LiteralMap['kind'] }
/**
 * An escaped whitespace scalar at display [from, to) of `run` that only its current raw context
 * forces, such as a typed space that ended its paragraph, written plainly once an edit puts text
 * beside it: encoded after `preceding` and before `following`, the text the edit writes next to it,
 * in `context`, it needs no escape. Every planner that writes text next to retained text asks this,
 * so a typed space never stays `\u{20}` after the writer goes on. Undefined otherwise.
 */
export function releasedSpace(raw: Uint8Array, node: EditableNode, run: LiteralRun, from: number, to: number, preceding: string, following: string, context: LiteralContext): Respelling | undefined {
  if (!forcedSpaceEscape(run, raw, node, from, to)) return undefined
  const text = run.text.slice(from, to), encoded = encodeLiteral(preceding + text + following, context, false)
  const shown = encoded?.maps.find(map => map.display.from <= preceding.length && preceding.length + text.length <= map.display.to)
  if (shown?.kind !== 'identity') return undefined
  const map = run.maps.find(map => map.kind === 'escape' && map.display.from === from && map.display.to === to)!
  return { range: { ...map.range }, spelling: text, kind: 'identity' }
}
/** `releasedSpace` for the scalar of `run` that ends at raw offset `at`, where an edit writes `after` (source) right after it. */
export function releasedSpaceBefore(raw: Uint8Array, node: EditableNode, run: LiteralRun, at: number, after: string): Respelling | undefined {
  const display = rawToDisplay(run, at)
  if (!display) return undefined
  const previous = scalarBefore(run.text, display), from = displayToRaw(run, previous)
  if (from === undefined) return undefined
  return releasedSpace(raw, node, run, previous, display, '', '', { ...literalContext(raw, from, at, node), after })
}
function decodeEncoded(raw: string, code: boolean): string | undefined {
  if (code) return wellFormed(raw) && !raw.includes('`') && !raw.includes('\r') && !raw.includes('\n') ? raw : undefined
  let text = ''
  for (let at = 0; at < raw.length;) {
    if (raw[at] !== '\\') {
      const codepoint = raw.codePointAt(at)!
      const value = String.fromCodePoint(codepoint)
      text += value; at += value.length; continue
    }
    let end = at + 2
    if (raw.slice(at+1, at+3) === 'u{') {
      const close = raw.indexOf('}', at+3)
      if (close < 0) return undefined
      end = close+1
    }
    const value = decodeEscape(raw.slice(at, end))
    if (value === undefined) return undefined
    text += value; at = end
  }
  return text
}
function decodeEscape(raw: string): string | undefined {
  const shorthand: Record<string, string> = { '...': '…', '~': '\u00a0', '-': '−', '--': '–', '---': '—', '-?': '\u00ad' }
  if (shorthand[raw]) return shorthand[raw]
  if (raw.startsWith('\\u{') && raw.endsWith('}')) {
    const digits = raw.slice(3, -1)
    if (!digits.length || ![...digits].every(value => '0123456789abcdefABCDEF'.includes(value))) return undefined
    const point = Number.parseInt(digits, 16)
    return point <= 0x10ffff && !(point >= 0xd800 && point <= 0xdfff) ? String.fromCodePoint(point) : undefined
  }
  if (raw.startsWith('\\') && [...raw.slice(1)].length === 1) return raw.slice(1)
  return undefined
}
function safeHref(href: string): boolean {
  if (!wellFormed(href) || [...href].some(value => value.trim() === '' || value === '\\' || value.charCodeAt(0) < 32 || value.charCodeAt(0) === 127)) return false
  const lower = href.toLowerCase()
  if (!(lower.startsWith('https://') || lower.startsWith('http://') || lower.startsWith('mailto:'))) return false
  try { const url = new URL(href); return url.protocol === 'mailto:' ? url.pathname.length > 0 : url.hostname.length > 0 } catch { return false }
}
function wellFormed(text: string): boolean {
  for (let i = 0; i < text.length; i++) {
    const code = text.charCodeAt(i)
    if (code >= 0xd800 && code <= 0xdbff) {
      const next = text.charCodeAt(++i)
      if (!(next >= 0xdc00 && next <= 0xdfff)) return false
    } else if (code >= 0xdc00 && code <= 0xdfff) return false
  }
  return true
}
function scalarBoundary(text: string, at: number): boolean {
  return Number.isSafeInteger(at) && at >= 0 && at <= text.length
    && !(at > 0 && text.charCodeAt(at-1) >= 0xd800 && text.charCodeAt(at-1) <= 0xdbff && text.charCodeAt(at) >= 0xdc00 && text.charCodeAt(at) <= 0xdfff)
}
function byteBoundary(bytes: Uint8Array, at: number): boolean {
  return Number.isSafeInteger(at) && at >= 0 && at <= bytes.length && (at === bytes.length || (bytes[at]! & 0xc0) !== 0x80)
    && !(at > 0 && bytes[at-1] === 13 && bytes[at] === 10)
}
