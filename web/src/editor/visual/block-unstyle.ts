/**
 * Plans turning a heading or a quote into a plain paragraph that keeps its text, as Backspace at
 * the start of the document does: the heading's `=` prefix, or `#quote[` and its `]`, go and the
 * text stays where it was. Text that would start a list item, a term or a heading on a line of its
 * own gets the escape that keeps it text. Any other block is refused. Nothing here applies an edit.
 */
import { rawBytes } from './raw-text'
import type { DocumentTransaction, EditRejected, SourceSnapshot } from './document-types'
import type { Projection, RawEdit } from './types'

const decoder = new TextDecoder()
const isSpace = (byte: number | undefined) => byte === 32 || byte === 9
const ends = (byte: number | undefined) => byte === undefined || isSpace(byte) || byte === 10 || byte === 13
const isDigit = (byte: number | undefined) => byte !== undefined && byte >= 48 && byte <= 57

/** The plan for block `block` of `projection`, or a refusal. */
export function planUnstyle(projection: Projection, block: number, snapshot: SourceSnapshot, historyGroup: string): DocumentTransaction | EditRejected {
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (projection.revision !== snapshot.revision) return reject('stale_revision')
  const node = projection.nodes[block], raw = rawBytes(snapshot.document.body)
  if (projection.mode !== 'visual' || raw.length !== projection.byteLength) return reject('source_mismatch')
  if (node?.kind !== 'editable' || !node.contentRange) return reject('unsupported_edit')
  const text = (from: number, to: number) => decoder.decode(raw.subarray(from, to))
  const content = node.contentRange
  let removed: { from: number; to: number }[]
  if (node.role === 'heading' && node.prefixRange && /^=+[ \t]*$/.test(text(node.prefixRange.from, node.prefixRange.to))) removed = [node.prefixRange]
  else if (node.role === 'quote' && text(node.range.from, content.from) === '#quote[' && text(content.to, node.range.to) === ']')
    removed = [{ from: node.range.from, to: content.from }, { from: content.to, to: node.range.to }]
  else return reject('unsupported_edit')
  const edits: RawEdit[] = removed.filter(range => range.from < range.to).map(range => ({ range: { ...range }, expected: text(range.from, range.to), insert: '' }))
  // An empty quote's two delimiters touch: they go as one edit.
  if (edits.length === 2 && edits[0]!.range.to === edits[1]!.range.from) edits.splice(0, 2, { range: { from: edits[0]!.range.from, to: edits[1]!.range.to }, expected: edits[0]!.expected + edits[1]!.expected, insert: '' })
  const escape = markerEscape(raw, content.from, content.to)
  if (escape !== undefined) {
    const touching = edits.find(edit => edit.range.to === escape)
    if (touching) touching.insert = '\\'
    else edits.push({ range: { from: escape, to: escape }, expected: '', insert: '\\' })
    edits.sort((a, b) => a.range.from - b.range.from)
  }
  const caret = node.range.from
  return { baseRevision: snapshot.revision, origin: 'visual', edits, selection: { anchor: content.from, head: content.from, affinity: 'after' },
    selectionAfter: { anchor: caret, head: caret, affinity: 'after' }, historyGroup }
}

/**
 * Where a `\` keeps the text in [from, to) from reading as a list, numbered or term item, or a
 * heading, once it starts a line: before its `-`, `+`, `/` or `=`, or before the period of its number.
 */
function markerEscape(raw: Uint8Array, from: number, to: number): number | undefined {
  let at = from
  while (at < to && isSpace(raw[at])) at++
  const byte = (index: number) => index < to ? raw[index] : undefined
  if (byte(at) === 45 || byte(at) === 43 || byte(at) === 47) return ends(byte(at + 1)) ? at : undefined
  if (byte(at) === 61) { let end = at; while (byte(end) === 61) end++; return ends(byte(end)) ? at : undefined }
  let period = at
  while (isDigit(byte(period))) period++
  return period > at && byte(period) === 46 && ends(byte(period + 1)) ? period : undefined
}
