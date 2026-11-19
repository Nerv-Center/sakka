/**
 * An empty block where no paragraph starts, such as the one the writing view shows after a body
 * holding only the hidden `sakka.typ` import, has no line of its own in the source yet. An edit
 * planned into it is planned against the body with the missing paragraph breaks already written
 * (the opened body), then turned into edits of the real body that write those breaks first. Spaces
 * and tabs between line breaks belong to a blank line, as Typst reads them. Nothing here applies
 * an edit; the planners and the adapter's guards decide as for any other edit.
 */
import { shiftNode } from './range-edit'
import { moveProjectionOffsets } from './projection-offsets'
import { rawBytes } from './raw-text'
import { createCoordinates } from './source-coordinates'
import { editMapper } from './table-projection'
import type { DocumentTransaction, RawSelection, SourceSnapshot } from './document-types'
import type { EditableNode, Projection, RawEdit } from './types'

/** The opened body and its projection, and where the breaks went. */
export type Opened = { projection: Projection; snapshot: SourceSnapshot; at: number; breaks: string }

/** The empty text block at raw offset `at` in `projection`, if there is one. */
export function emptyBlockAt(projection: Projection, at: number): EditableNode | undefined {
  return projection.nodes.find((node): node is EditableNode => node.kind === 'editable' && node.range.from === at && node.range.to === at
    && (node.role === undefined || node.role === 'heading' || node.role === 'listItem' || node.role === 'quote'))
}

/**
 * The paragraph breaks missing before `node`: none for a block with content, at the body's start or
 * after a blank line; undefined when the body has no line ending to use there.
 */
export function paragraphOpening(body: string, raw: Uint8Array, node: EditableNode): string | undefined {
  const at = node.range.from
  if (at !== node.range.to || at === 0) return ''
  let index = at, breaks = 0
  while (index > 0 && breaks < 2) {
    const byte = raw[index - 1]
    if (byte === 32 || byte === 9) index--
    else if (byte === 10) { index--; if (raw[index - 1] === 13) index--; breaks++ }
    else if (byte === 13) { index--; breaks++ }
    else break
  }
  if (breaks >= 2 || index === 0) return ''
  const eol = createCoordinates(body).paragraphSeparator(at)
  return typeof eol === 'string' ? eol.repeat(2 - breaks) : undefined
}

/** `projection` with `breaks` written before `node`: a separator holds them and every later node moves after them. */
export function openProjection(projection: Projection, node: EditableNode, breaks: string): Projection {
  const at = node.range.from, size = rawBytes(breaks).length, map = editMapper([{ range: { from: at, to: at }, expected: '', insert: breaks }])
  const index = projection.nodes.indexOf(node)
  const nodes = projection.nodes.flatMap((value, position) => position < index ? [value]
    : position === index ? [{ kind: 'opaque' as const, range: { from: at, to: at + size }, reason: 'paragraph_separator' as const }, shiftNode(value, size, map)]
      : [shiftNode(value, size, map)])
  return { ...projection, byteLength: projection.byteLength + size, nodes, ...moveProjectionOffsets(projection, map.point),
    diagnostics: projection.diagnostics.map(diagnostic => ({ ...diagnostic, range: map.range(diagnostic.range) })) }
}

/** The opened body for an edit into `node`, or undefined when `node` needs no breaks or has no line ending to use. */
export function openBlock(projection: Projection, snapshot: SourceSnapshot, node: EditableNode): Opened | undefined {
  const body = snapshot.document.body, raw = rawBytes(body), breaks = paragraphOpening(body, raw, node)
  if (!breaks || projection.nodes.indexOf(node) < 0) return undefined
  const at = node.range.from, split = new TextDecoder().decode(raw.subarray(0, at)).length
  return { projection: openProjection(projection, node, breaks), at, breaks,
    snapshot: { ...snapshot, document: { ...snapshot.document, body: body.slice(0, split) + breaks + body.slice(split) } } }
}

/** The opened body for an edit collapsed at raw offset `from` === `to` in an empty block that needs breaks. */
export function openingAt(projection: Projection, snapshot: SourceSnapshot, from: number, to: number): Opened | undefined {
  const block = from === to ? emptyBlockAt(projection, from) : undefined
  return block && openBlock(projection, snapshot, block)
}

/** A raw offset in the real body moved into the opened body: offsets from the block's start on move after the breaks. */
export function intoOpened(opened: Opened, offset: number): number {
  return offset >= opened.at ? offset + rawBytes(opened.breaks).length : offset
}
/** A raw offset in the opened body before the edits moved back into the real body; an offset inside the breaks goes before them. */
function outOfOpened(opened: Opened, offset: number): number {
  const size = rawBytes(opened.breaks).length
  return offset >= opened.at + size ? offset - size : Math.min(offset, opened.at)
}
const selectionOut = (opened: Opened, selection: RawSelection): RawSelection =>
  ({ ...selection, anchor: outOfOpened(opened, selection.anchor), head: outOfOpened(opened, selection.head) })
export const selectionIntoOpened = (opened: Opened, selection: RawSelection): RawSelection =>
  ({ ...selection, anchor: intoOpened(opened, selection.anchor), head: intoOpened(opened, selection.head) })

/**
 * A transaction planned against the opened body as one against the real body: the breaks join the
 * edit that starts right after them, or go in as their own edit. Its result, and so its caret after,
 * is the same body. Undefined when an edit would change the breaks themselves.
 */
export function closeTransaction(opened: Opened, transaction: DocumentTransaction): DocumentTransaction | undefined {
  const size = rawBytes(opened.breaks).length, end = opened.at + size
  const edits: RawEdit[] = []
  let joined = false
  for (const edit of [...transaction.edits].sort((a, b) => a.range.from - b.range.from || a.range.to - b.range.to)) {
    if (edit.range.to <= opened.at) { edits.push(edit); continue }
    if (edit.range.from < end) return undefined
    const range = { from: edit.range.from - size, to: edit.range.to - size }
    if (edit.range.from === end && !joined) { edits.push({ range: { from: opened.at, to: range.to }, expected: edit.expected, insert: opened.breaks + edit.insert }); joined = true }
    else edits.push({ ...edit, range })
  }
  if (!joined) {
    const position = edits.findIndex(edit => edit.range.from >= opened.at)
    edits.splice(position < 0 ? edits.length : position, 0, { range: { from: opened.at, to: opened.at }, expected: '', insert: opened.breaks })
  }
  return { ...transaction, edits, selection: selectionOut(opened, transaction.selection) }
}
