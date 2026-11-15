// Plans a new `#media` or `#youtube` block at the caret or a drop point, with the `sakka.typ` import it needs.
import { typstString } from '../typst-string'
import { inlineNodes, planVisualEdit, rawToDisplay } from './projection'
import { tableInsertionPadding } from './table-authoring'
import { YOUTUBE_ID } from './video-link'
import type { DocumentTransaction, EditRejected, RawSelection, SourceSnapshot } from './document-types'
import type { EditableNode, LiteralRun, Projection, RawEdit } from './types'

export type MediaInsert = { call: 'media'; name: string } | { call: 'youtube'; videoId: string }
/** `before` names a top-level node; `block === nodes.length` means the end of the body. */
export type InsertPoint = { kind: 'caret'; selection: RawSelection } | { kind: 'before'; block: number }

const encoder = new TextEncoder(), decoder = new TextDecoder('utf-8', { fatal: true })
const size = (text: string) => encoder.encode(text).length
const label = /^<[^\s<>]+>$/
const blank = (byte: number | undefined) => byte === 32 || byte === 9 || byte === 10 || byte === 13

/**
 * Inserts the call as its own block:
 * - a collapsed caret in an unmarked run of a plain paragraph splits the paragraph there, or goes
 *   before or after it at its edges;
 * - a caret anywhere else goes after the top-level block holding it;
 * - a drop point goes at the start of the named block's line when only indentation precedes it, at
 *   the block's start otherwise, or at the end of the body.
 * Labels that follow the chosen point belong to the element before it, so the call goes after them;
 * text after the last label on its line refuses the insert.
 * Missing paragraph breaks around the block are added. When no earlier `sakka.typ` import binds the
 * call, its import list is extended, or a new import is written at the start of the body.
 * Insertion after a point where `media` or `youtube` is rebound is refused.
 */
export function planMediaInsert(projection: Projection, insert: MediaInsert, point: InsertPoint, snapshot: SourceSnapshot): DocumentTransaction | EditRejected {
  const reject = (code: EditRejected['code'] = 'unsupported_edit'): EditRejected => ({ kind: 'rejected', revision: snapshot.revision, code })
  if (projection.revision !== snapshot.revision || projection.mode !== 'visual') return reject('stale_revision')
  const call = callText(insert)
  if (call === undefined) return reject()
  const body = snapshot.document.body, raw = encoder.encode(body)
  const chosen = point.kind === 'caret' ? caretPoint(projection, point.selection, snapshot) : dropPoint(projection, point.block, raw)
  if (typeof chosen !== 'number') return chosen ?? reject()
  const at = passLabels(raw, chosen)
  if (at === undefined) return reject()
  if (projection.mediaInsertionEnd !== undefined && at > projection.mediaInsertionEnd) return reject()
  const padding = tableInsertionPadding(body, at)
  if (!padding) return reject('invalid_boundary')
  const block = padding.prefix + call + padding.suffix
  const imported = projection.sakkaImport && projection.sakkaImport.range.to <= at ? projection.sakkaImport : undefined
  const item: { at: number; text: string } | undefined = !imported
    ? { at: 0, text: `#import "sakka.typ": ${insert.call}` + padding.eol + padding.eol }
    : imported.wildcard || imported.names.includes(insert.call) ? undefined : { at: imported.itemsEnd, text: `, ${insert.call}` }
  const edit = (offset: number, text: string): RawEdit => ({ range: { from: offset, to: offset }, expected: '', insert: text })
  const edits = !item ? [edit(at, block)] : item.at === at ? [edit(at, item.text + block)] : [edit(item.at, item.text), edit(at, block)]
  const end = at + (item ? size(item.text) : 0) + size(padding.prefix + call)
  return { baseRevision: snapshot.revision, origin: 'toolbar', edits,
    selection: point.kind === 'caret' ? { ...point.selection } : { anchor: at, head: at, affinity: 'after' },
    selectionAfter: { anchor: end, head: end, affinity: 'after' },
    historyGroup: `media:insert:${snapshot.revision}` }
}

function callText(insert: MediaInsert): string | undefined {
  if (insert.call === 'media') return typeof insert.name === 'string' && insert.name ? `#media(${typstString(insert.name)})` : undefined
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
    while (from < raw.length && blank(raw[from])) from++
    if (raw[from] !== 60) break
    let to = from + 1
    while (to < raw.length && !blank(raw[to]) && raw[to] !== 60 && raw[to] !== 62) to++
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
