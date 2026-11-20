/**
 * Plans turning a heading or a quote into a plain paragraph that keeps its text, as Backspace at
 * the start of the document does: the heading's `=` prefix, or `#quote[` and its `]` (or `#quote([`
 * and `])`), go and the text stays where it was. Text that would start a list item, a term or a
 * heading on a line of its own gets the escape that keeps it text, and text on the very next line
 * stays a paragraph of its own. Any other block is refused. Nothing here applies an edit.
 */
import { createCoordinates } from './source-coordinates'
import { rawBytes } from './raw-text'
import type { DocumentTransaction, EditRejected, SourceSnapshot } from './document-types'
import type { EditableNode, Projection, RawEdit } from './types'

const decoder = new TextDecoder()
/** The quote spellings this removes: its body as a trailing content block, or in parentheses. */
const QUOTE_DELIMITERS = [['#quote[', ']'], ['#quote([', '])']] as const
const isSpace = (byte: number | undefined) => byte === 32 || byte === 9
const ends = (byte: number | undefined) => byte === undefined || isSpace(byte) || byte === 10 || byte === 13
const isDigit = (byte: number | undefined) => byte !== undefined && byte >= 48 && byte <= 57

/** The plan for block `block` of `projection`, or a refusal. */
export function planUnstyle(projection: Projection, block: number, snapshot: SourceSnapshot, historyGroup: string): DocumentTransaction | EditRejected {
  const reject = (code: EditRejected['code']): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (projection.revision !== snapshot.revision) return reject('stale_revision')
  const node = projection.nodes[block], body = snapshot.document.body
  if (projection.mode !== 'visual' || rawBytes(body).length !== projection.byteLength) return reject('source_mismatch')
  if (node?.kind !== 'editable') return reject('unsupported_edit')
  const edits = unstyleEdits(body, node)
  if (!edits) return reject('unsupported_edit')
  const content = node.contentRange!, caret = node.range.from
  return { baseRevision: snapshot.revision, origin: 'visual', edits, selection: { anchor: content.from, head: content.from, affinity: 'after' },
    selectionAfter: { anchor: caret, head: caret, affinity: 'after' }, historyGroup }
}

/**
 * The edits that make heading or quote `node` of `body` a plain paragraph, ascending and not
 * touching; undefined for any other block or markup this does not recognise. When more text
 * follows the block with fewer than two line breaks between, a break is added so that text stays
 * a paragraph of its own.
 */
export function unstyleEdits(body: string, node: EditableNode): RawEdit[] | undefined {
  const raw = rawBytes(body), content = node.contentRange
  if (!content) return undefined
  const text = (from: number, to: number) => decoder.decode(raw.subarray(from, to))
  const edits: RawEdit[] = []
  const add = (from: number, to: number, insert: string) => edits.push({ range: { from, to }, expected: text(from, to), insert })
  if (node.role === 'heading' && node.prefixRange && /^=+[ \t]*$/.test(text(node.prefixRange.from, node.prefixRange.to))) add(node.prefixRange.from, node.prefixRange.to, '')
  else if (node.role === 'quote' && QUOTE_DELIMITERS.some(([open, close]) => text(node.range.from, content.from) === open && text(content.to, node.range.to) === close)) {
    add(node.range.from, content.from, ''); add(content.to, node.range.to, '')
  } else return undefined
  const escape = markerEscape(raw, content.from, content.to)
  if (escape !== undefined) add(escape, escape, '\\')
  const breaks = breaksAfter(raw, node.range.to)
  if (breaks !== undefined && breaks < 2) {
    const eol = createCoordinates(body).paragraphSeparator(node.range.to)
    if (typeof eol !== 'string') return undefined
    add(node.range.to, node.range.to, eol.repeat(2 - breaks))
  }
  edits.sort((a, b) => a.range.from - b.range.from || a.range.to - b.range.to)
  // Edits that touch go as one, so an empty quote's delimiters and the escape or break beside them are one edit.
  return edits.reduce<RawEdit[]>((joined, edit) => {
    const last = joined.at(-1)
    if (last && last.range.to === edit.range.from) joined[joined.length - 1] = { range: { from: last.range.from, to: edit.range.to }, expected: last.expected + edit.expected, insert: last.insert + edit.insert }
    else joined.push(edit)
    return joined
  }, [])
}

/** The line breaks between `at` and the next text, counting spaces and tabs as blank; undefined when only blank bytes follow. */
function breaksAfter(raw: Uint8Array, at: number): number | undefined {
  let breaks = 0
  while (at < raw.length) {
    const byte = raw[at]
    if (isSpace(byte)) at++
    else if (byte === 13) { at += raw[at + 1] === 10 ? 2 : 1; breaks++ }
    else if (byte === 10) { at++; breaks++ }
    else return breaks
  }
  return undefined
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
