// Plans a new `#media` or `#youtube` block at the caret or a drop point, with the `sakka.typ` import it needs.
import { typstString } from '../typst-string'
import { inlineNodes, planVisualEdit, rawToDisplay } from './projection'
import { tableInsertionPadding } from './table-authoring'
import { YOUTUBE_ID } from './video-link'
import { byteSize, isBlankByte, rawBytes } from './raw-text'
import type { DocumentTransaction, EditRejected, RawSelection, SourceSnapshot } from './document-types'
import type { EditableNode, LiteralRun, Projection, RawEdit } from './types'

/** A `media` call carries `alt` and `caption` as arguments when they are not empty. */
export type MediaInsert = { call: 'media'; name: string; alt?: string; caption?: string } | { call: 'youtube'; videoId: string }
/** `before` names a top-level node; `block === nodes.length` means the end of the body. */
export type InsertPoint = { kind: 'caret'; selection: RawSelection } | { kind: 'before'; block: number }

const decoder = new TextDecoder('utf-8', { fatal: true })
const label = /^<[^\s<>]+>$/

/**
 * Inserts the call as its own block:
 * - a collapsed caret in an unmarked run of a plain paragraph splits the paragraph there, or goes
 *   before or after it at its edges;
 * - a caret anywhere else goes after the top-level block holding it;
 * - a drop point goes at the start of the named block's line when only indentation precedes it, at
 *   the block's start otherwise, or at the end of the body.
 * Labels that follow the chosen point belong to the element before it, so the call goes after them;
 * text after the last label on its line refuses the insert.
 * Missing paragraph breaks around the block are added. When the `sakka.typ` import comes before the
 * point, its import list is extended when it lacks the call. When it comes after the point, on a line
 * of its own and after no media block, it moves to the start of the body with the call added; with no
 * import, a new one is written there.
 * Insertion after a point where `media` or `youtube` is rebound is refused.
 */
export function planMediaInsert(projection: Projection, insert: MediaInsert, point: InsertPoint, snapshot: SourceSnapshot): DocumentTransaction | EditRejected {
  const reject = (code: EditRejected['code'] = 'unsupported_edit'): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (projection.revision !== snapshot.revision || projection.mode !== 'visual') return reject('stale_revision')
  const call = callText(insert)
  if (call === undefined) return reject()
  const body = snapshot.document.body, raw = rawBytes(body)
  const chosen = point.kind === 'caret' ? caretPoint(projection, point.selection, snapshot) : dropPoint(projection, point.block, raw)
  if (typeof chosen !== 'number') return chosen ?? reject()
  const at = passLabels(raw, chosen)
  if (at === undefined) return reject()
  if (projection.mediaInsertionEnd !== undefined && at > projection.mediaInsertionEnd) return reject()
  const padding = tableInsertionPadding(body, at)
  if (!padding) return reject('invalid_boundary')
  const block = padding.prefix + call + padding.suffix
  const existing = projection.sakkaImport, imported = existing && existing.range.to <= at ? existing : undefined
  // An import after the point that no media call comes before moves to the top, so the post keeps one import.
  const moved = !imported && existing ? movableImport(projection, existing, raw) : undefined
  const listed = (names: readonly string[], wildcard: boolean) => wildcard || names.includes(insert.call)
  const item: { at: number; text: string } | undefined = moved && existing
    ? { at: 0, text: decoder.decode(raw.subarray(existing.range.from, existing.itemsEnd)) + (listed(existing.names, existing.wildcard) ? '' : `, ${insert.call}`)
      + decoder.decode(raw.subarray(existing.itemsEnd, existing.range.to)) + padding.eol + padding.eol }
    : !imported ? { at: 0, text: `#import "sakka.typ": ${insert.call}` + padding.eol + padding.eol }
      : listed(imported.names, imported.wildcard) ? undefined : { at: imported.itemsEnd, text: `, ${insert.call}` }
  const edit = (offset: number, text: string, to = offset): RawEdit => ({ range: { from: offset, to }, expected: decoder.decode(raw.subarray(offset, to)), insert: text })
  // The moved import's old line goes with the blank space after it; a removal that starts at the point joins the block's edit.
  const placed = moved && moved.from === at ? edit(at, block, moved.to) : edit(at, block)
  const removal = moved && moved.from !== at ? [edit(moved.from, '', moved.to)] : []
  const edits = [...(!item ? [placed] : item.at === at ? [{ ...placed, insert: item.text + block }] : [edit(item.at, item.text), placed]), ...removal]
  const end = at + (item ? byteSize(item.text) : 0) + byteSize(padding.prefix + call)
  return { baseRevision: snapshot.revision, origin: 'toolbar', edits,
    selection: point.kind === 'caret' ? { ...point.selection } : { anchor: at, head: at, affinity: 'after' },
    selectionAfter: { anchor: end, head: end, affinity: 'after' },
    historyGroup: `media:insert:${snapshot.revision}` }
}

/**
 * The bytes to remove when the `sakka.typ` import moves to the top of the body: its line and the blank
 * space after it, or before it when it ends the body. Undefined when a media block comes before it,
 * which the import might not bind once moved, or when anything else shares its line.
 */
function movableImport(projection: Projection, imported: NonNullable<Projection['sakkaImport']>, raw: Uint8Array): { from: number; to: number } | undefined {
  if (projection.nodes.some(node => node.kind === 'editable' && node.media && node.range.from < imported.range.from)) return undefined
  let from = imported.range.from, to = imported.range.to
  while (from > 0 && (raw[from - 1] === 32 || raw[from - 1] === 9)) from--
  if (from > 0 && raw[from - 1] !== 10 && raw[from - 1] !== 13) return undefined
  while (to < raw.length && (raw[to] === 32 || raw[to] === 9)) to++
  if (to < raw.length && raw[to] !== 10 && raw[to] !== 13) return undefined
  while (to < raw.length && isBlankByte(raw[to])) to++
  if (to === raw.length) while (from > 0 && isBlankByte(raw[from - 1])) from--
  return { from, to }
}

function callText(insert: MediaInsert): string | undefined {
  if (insert.call === 'media') {
    if (typeof insert.name !== 'string' || !insert.name) return undefined
    const text = (name: 'alt' | 'caption', value: unknown) => typeof value === 'string' && value ? `, ${name}: ${typstString(value)}` : ''
    return `#media(${typstString(insert.name)}${text('alt', insert.alt)}${text('caption', insert.caption)})`
  }
  if (insert.call === 'youtube') return typeof insert.videoId === 'string' && YOUTUBE_ID.test(insert.videoId) ? `#youtube("https://www.youtube.com/watch?v=${insert.videoId}")` : undefined
  return undefined
}

/** The byte offset for a caret point; undefined refuses it, a rejection from the split proof is returned as it is. */
function caretPoint(projection: Projection, selection: RawSelection, snapshot: SourceSnapshot): number | EditRejected | undefined {
  if (!snapshot.document.body) return 0
  const head = selection.head
  const holds = (node: { range: { from: number; to: number } }) => node.range.from <= head && head <= node.range.to
  if (selection.anchor === head) {
    const paragraph = projection.nodes.find((node): node is EditableNode => node.kind === 'editable' && node.role === undefined && holds(node))
    let run: LiteralRun | undefined, display: number | undefined
    for (const child of paragraph ? inlineNodes(paragraph) : []) {
      if (child.kind !== 'text' || child.marks.length) continue
      display = rawToDisplay(child, head)
      if (display !== undefined) { run = child; break }
    }
    if (paragraph && run && display !== undefined) {
      if (head === paragraph.range.from) return head
      if (head === paragraph.range.to) return head
      const proved = planVisualEdit(projection, { kind: 'paragraph', nodeRange: paragraph.range,
        selection: { runRange: run.range, anchor: display, head: display, affinity: selection.affinity } }, snapshot)
      return 'kind' in proved ? proved : head
    }
  }
  const node = projection.nodes.find(node => node.kind === 'editable' && holds(node)) ?? projection.nodes.find(holds)
  return node?.range.to
}

/** The byte offset for a drop point, at the start of its line when only indentation precedes the block. */
function dropPoint(projection: Projection, block: number, raw: Uint8Array): number | undefined {
  if (!Number.isInteger(block) || block < 0 || block > projection.nodes.length) return undefined
  if (block === projection.nodes.length) return projection.byteLength
  const node = projection.nodes[block]!
  if (node.kind === 'opaque' && node.reason === 'paragraph_separator') return undefined
  let line = node.range.from
  while (line > 0 && (raw[line - 1] === 32 || raw[line - 1] === 9)) line--
  return line === 0 || raw[line - 1] === 10 || raw[line - 1] === 13 ? line : node.range.from
}

/**
 * The offset after the labels that follow `at` across spaces and line breaks, or `at` when none do.
 * Undefined when text follows the last label on its line: the call cannot go between them.
 */
function passLabels(raw: Uint8Array, at: number): number | undefined {
  let end = at
  for (;;) {
    let from = end
    while (from < raw.length && isBlankByte(raw[from])) from++
    if (raw[from] !== 60) break
    let to = from + 1
    while (to < raw.length && !isBlankByte(raw[to]) && raw[to] !== 60 && raw[to] !== 62) to++
    if (raw[to] !== 62) break
    let text: string
    try { text = decoder.decode(raw.subarray(from, to + 1)) } catch { break }
    if (!label.test(text)) break
    end = to + 1
  }
  if (end === at) return at
  let rest = end
  while (rest < raw.length && (raw[rest] === 32 || raw[rest] === 9)) rest++
  return rest === raw.length || raw[rest] === 10 || raw[rest] === 13 ? end : undefined
}
