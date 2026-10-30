import type { DocumentEnvelope, DocumentTransaction, RawSelection } from './document-types'
import type { RawEdit } from './types'

/** Bounded semantic history: raw inverse edits, never complete source/header snapshots. */
export type HistoryStep = {
  edits: RawEdit[]; inverseEdits: RawEdit[]
  envelope: { before: DocumentEnvelope; after: DocumentEnvelope }
  selectionBefore: RawSelection; selectionAfter: RawSelection
}
export type HistoryGroup = { steps: HistoryStep[]; bytes: number; origin: DocumentTransaction['origin']; key: string; at: number; typing: boolean }
const MAX_GROUPS = 100
const MAX_BYTES = 32 * 1024 * 1024
export class SourceHistory {
  private past: HistoryGroup[] = []
  private future: HistoryGroup[] = []
  private open = false
  fits(step: HistoryStep): boolean { return stepBytes(step) <= MAX_BYTES }
  close(): void { this.open = false }
  record(step: HistoryStep, tx: DocumentTransaction): void {
    const bytes = stepBytes(step), at = Date.now(), last = this.past.at(-1)
    const edit = step.edits[0]
    const typing = (tx.origin === 'source' || tx.origin === 'visual') && step.edits.length === 1 && edit !== undefined
      && Object.keys(step.envelope.after).length === 0
      && step.selectionBefore.anchor === step.selectionBefore.head
      && ((edit.expected === '' && edit.range.from === step.selectionBefore.head)
        || (edit.insert === '' && (edit.range.from === step.selectionBefore.head
          || edit.range.to === step.selectionBefore.head)))
    const prior = last?.steps.at(-1)?.selectionAfter
    const continuous = prior?.anchor === step.selectionBefore.anchor && prior?.head === step.selectionBefore.head
      && prior?.affinity === step.selectionBefore.affinity
    if (this.open && last && last.typing && typing && continuous && last.origin === tx.origin && last.key === tx.historyGroup
      && at >= last.at && at - last.at <= 500 && last.bytes + bytes <= MAX_BYTES) {
      const previous = last.steps.at(-1)!
      const merged = coalesce(previous, step)
      if (merged) {
        last.steps[last.steps.length - 1] = merged
        last.bytes += stepBytes(merged) - stepBytes(previous)
      } else { last.steps.push(step); last.bytes += bytes }
      last.at = at
    } else this.past.push({ steps: [step], bytes, origin: tx.origin, key: tx.historyGroup, at, typing })
    this.future = []
    this.open = typing
    let retained = this.past.reduce((sum, item) => sum + item.bytes, 0)
    while (this.past.length > MAX_GROUPS || retained > MAX_BYTES) retained -= this.past.shift()!.bytes
  }
  undo(): HistoryGroup | undefined {
    this.close()
    const group = this.past.pop()
    if (group) this.future.push(group)
    return group
  }
  redo(): HistoryGroup | undefined {
    this.close()
    const group = this.future.pop()
    if (group) this.past.push(group)
    return group
  }
}
function stepBytes(step: HistoryStep): number { return new TextEncoder().encode(JSON.stringify(step)).length }

/** Combine only contiguous pure edits whose raw base coordinates prove their order. */
function coalesce(previous: HistoryStep, next: HistoryStep): HistoryStep | undefined {
  if (previous.edits.length !== 1 || next.edits.length !== 1) return undefined
  const a = previous.edits[0]!, b = next.edits[0]!
  let edit: RawEdit | undefined
  if (a.expected === '' && b.expected === '' && a.range.from === a.range.to && b.range.from === b.range.to
    && b.range.from === a.range.from + new TextEncoder().encode(a.insert).length) {
    edit = { range: { ...a.range }, expected: '', insert: a.insert + b.insert }
  } else if (a.insert === '' && b.insert === '' && a.expected !== '' && b.expected !== '') {
    if (b.range.to === a.range.from) {
      edit = { range: { from: b.range.from, to: a.range.to }, expected: b.expected + a.expected, insert: '' }
    } else if (b.range.from === a.range.from) {
      edit = { range: { from: a.range.from, to: a.range.to + b.range.to - b.range.from }, expected: a.expected + b.expected, insert: '' }
    }
  }
  if (!edit) return undefined
  const inverse: RawEdit = { range: { from: edit.range.from, to: edit.range.from + new TextEncoder().encode(edit.insert).length },
    expected: edit.insert, insert: edit.expected }
  return { edits: [edit], inverseEdits: [inverse], envelope: previous.envelope,
    selectionBefore: previous.selectionBefore, selectionAfter: next.selectionAfter }
}
