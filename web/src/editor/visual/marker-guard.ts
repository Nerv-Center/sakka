/**
 * Refuses raw edits that would turn a kept bold or emphasis marker into text. Typst reads a `*`
 * or `_` between two word characters as text, so an edit next to a marker it keeps must not leave
 * a word character on both sides of it. Every transaction the writing view applies passes this
 * check. Markers an edit writes itself are the planner's to check; this looks only at kept
 * markers that touch an edit, on their outer or their inner side.
 */
import { inlineNodes, inWord } from './projection'
import { mapRawOffset } from './media-uploads'
import { flattenTables } from './table-projection'
import type { Projection, RawEdit } from './types'

const encoder = new TextEncoder()
const isMarker = (byte: number | undefined) => byte === 42 || byte === 95

/**
 * Whether applying `edits` to `body`, which `projection` describes, leaves a strong or emphasis
 * marker outside every edit with a word character on both sides: an opener or a closer that starts
 * at an edit's `to` or ends at its `from`. Its neighbours are read in the result, so inserted text,
 * the kept text across a deletion and a touching edit's text all count.
 */
export function gluesMarker(projection: Projection, body: string, edits: readonly RawEdit[]): boolean {
  // Only the byte before an edit or the byte at its end can be such a marker. Their marks are
  // looked up in the blocks holding them, so an edit next to no marker costs no whole-body work.
  const markers = new Set<number>()
  for (const { range } of edits) for (const at of [range.to, range.from - 1]) if (markAt(projection, at)) markers.add(at)
  if (!markers.size) return false
  const raw = encoder.encode(body)
  if (raw.length !== projection.byteLength) return false
  const sorted = [...edits].sort((a, b) => a.range.from - b.range.from || a.range.to - b.range.to)
  const kept = (at: number) => isMarker(raw[at]) && !sorted.some(edit => edit.range.from <= at && at < edit.range.to)
  const result = apply(raw, sorted)
  return [...markers].some(at => {
    if (!kept(at)) return false
    const moved = mapRawOffset(at, sorted, 'after')
    return inWord(result, moved, moved + 1)
  })
}

/**
 * Whether a strong or emphasis mark in the block holding byte `at` opens at `at` or closes right
 * after it. The blocks are in source order, so the block is found by binary search.
 */
function markAt(projection: Projection, at: number): boolean {
  const nodes = projection.nodes
  let low = 0, high = nodes.length
  while (low < high) { const mid = (low + high) >>> 1; if (nodes[mid]!.range.from <= at) low = mid + 1; else high = mid }
  const node = nodes[low - 1]
  if (at < 0 || !node || node.kind !== 'editable' || at >= node.range.to) return false
  for (const block of flattenTables({ ...projection, nodes: [node] }).projection.nodes) {
    if (block.kind !== 'editable') continue
    for (const child of inlineNodes(block)) {
      if (child.kind === 'text' && child.marks.some(mark => (mark.kind === 'strong' || mark.kind === 'emphasis')
        && (mark.range.from === at || mark.range.to === at + 1))) return true
    }
  }
  return false
}

/** The bytes after `edits`, which are ascending and do not overlap. */
function apply(raw: Uint8Array, edits: readonly RawEdit[]): Uint8Array {
  const parts: Uint8Array[] = []
  let at = 0
  for (const edit of edits) {
    parts.push(raw.subarray(at, edit.range.from), encoder.encode(edit.insert))
    at = edit.range.to
  }
  parts.push(raw.subarray(at))
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0))
  let offset = 0
  for (const part of parts) { out.set(part, offset); offset += part.length }
  return out
}
