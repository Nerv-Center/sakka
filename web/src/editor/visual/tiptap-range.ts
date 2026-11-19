import type { EditorState, Transaction } from '@tiptap/pm/state'
import { displayToRaw } from './projection'
import type { InlineRun } from './clipboard'
import type { RangeEdit } from './range-edit'
import type { VisualBlock, VisualFrame } from './tiptap-presentation'
import type { ProjectionNode } from './types'

/** Blocks whose text the range planner can join: prose, headings, list items and quotes. */
const isTextBlock = (node: ProjectionNode | undefined) =>
  node?.kind === 'editable' && (node.role === undefined || node.role === 'heading' || node.role === 'listItem' || node.role === 'quote')

/**
 * The raw byte at a ProseMirror position. A range start takes the run holding the character
 * after the position and a range end the run holding the character before it, so each end
 * stays with the content it selects. At the edge of a block outside any run, a block other
 * than text is held at its first or last byte that is not whitespace.
 */
export function pointToRaw(frame: VisualFrame, position: number, side: 'start' | 'end'): number | undefined {
  const inner = frame.runs.find(item => side === 'start' ? item.from <= position && position < item.to : item.from < position && position <= item.to)
  const item = inner ?? frame.runs.find(item => item.from <= position && position <= item.to)
  if (item) return displayToRaw(item.run, position - item.from)
  const edge = (block: VisualBlock, at: 'from' | 'to') => {
    const node = frame.projection.nodes[block.node]!
    return isTextBlock(node) ? node.range[at] : block.source[at]
  }
  const opening = frame.blocks.find(block => block.from === position), closing = frame.blocks.find(block => block.to === position)
  if (side === 'start') return opening ? edge(opening, 'from') : closing ? edge(closing, 'to') : undefined
  return closing ? edge(closing, 'to') : opening ? edge(opening, 'from') : undefined
}

/**
 * Backspace or Delete with an empty selection at the edge of a text block: the join with the
 * neighbouring text block, 'select' when the neighbour is a block to select before removing,
 * 'unstyle' with the block's index for Backspace at the start of a heading or quote that opens the
 * document, 'none' at the start or end of the document otherwise. Undefined anywhere else.
 */
export function boundaryEdit(frame: VisualFrame, state: EditorState, direction: 'backward' | 'forward', historyGroup: string): RangeEdit | { kind: 'unstyle'; block: number } | 'select' | 'none' | undefined {
  const selected = state.selection
  if (!selected.empty || !selected.$head.parent.inlineContent) return undefined
  const head = selected.head, $head = selected.$head
  if (direction === 'backward' ? $head.parentOffset !== 0 : $head.parentOffset !== $head.parent.content.size) return undefined
  const index = frame.blocks.findIndex(block => block.from < head && head < block.to)
  const current = frame.blocks[index], node = current && frame.projection.nodes[current.node]
  if (!node || !isTextBlock(node)) return undefined
  const neighbour = frame.blocks[direction === 'backward' ? index - 1 : index + 1]
  if (!neighbour) return direction === 'backward' && node.kind === 'editable' && (node.role === 'heading' || node.role === 'quote') ? { kind: 'unstyle', block: current.node } : 'none'
  const other = frame.projection.nodes[neighbour.node]!
  if (!isTextBlock(other)) return 'select'
  const [from, to] = direction === 'backward' ? [other.range.to, node.range.from] : [node.range.to, other.range.from]
  const caret = pointToRaw(frame, head, direction === 'backward' ? 'start' : 'end') ?? (direction === 'backward' ? to : from)
  return { from, to, content: [], selection: { anchor: caret, head: caret, affinity: 'after' }, historyGroup }
}

/**
 * The range edit for a transaction that deletes the selection or types text over it, when
 * the selection spans runs or blocks. Undefined for any other transaction and for a selection
 * inside one run, which the literal path edits.
 */
export function selectionEdit(frame: VisualFrame, state: EditorState, next: Transaction, historyGroup: string): RangeEdit | undefined {
  const selected = state.selection, { from, to } = selected
  if (selected.empty || frame.runs.some(item => item.from <= from && to <= item.to)) return undefined
  const removed = state.tr.deleteSelection().doc
  let content: InlineRun[] = []
  if (!next.doc.eq(removed)) {
    const start = removed.content.findDiffStart(next.doc.content), ends = removed.content.findDiffEnd(next.doc.content)
    if (start === null || !ends) return undefined
    const end = ends.b + Math.max(0, start - Math.min(ends.a, ends.b))
    const text = next.doc.textBetween(start, end)
    if (!text || !state.tr.insertText(text).doc.eq(next.doc)) return undefined
    content = [{ kind: 'text', text }]
  }
  const rawFrom = pointToRaw(frame, from, 'start'), rawTo = pointToRaw(frame, to, 'end')
  if (rawFrom === undefined || rawTo === undefined || rawFrom > rawTo) return undefined
  const forward = selected.anchor <= selected.head
  return { from: rawFrom, to: rawTo, content, selection: { anchor: forward ? rawFrom : rawTo, head: forward ? rawTo : rawFrom, affinity: 'after' }, historyGroup }
}
