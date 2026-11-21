/**
 * Input the writing view keeps while it cannot apply it yet, because it waits for the parse of an earlier change:
 * text, keys, pastes, pointer selections and commands, in the order they were sent. Nothing here applies a step;
 * the view runs each one through the handlers live input takes once it can.
 *
 * A step that carries a position records offsets in the session's body at the revision it was read at. Every
 * change made while steps are held is recorded, so the position is mapped through the changes made after it when
 * the step runs: text inserted at a caret, or at the start of a range, stays before it; text inserted at the end
 * of a range stays after it.
 */
import { mapRawOffset } from './media-uploads'
import type { RawSelection } from './document-types'
import type { RawEdit } from './types'

/** A keydown as the view replays it. */
export type KeyStroke = { key: string; code: string; shiftKey: boolean; ctrlKey: boolean; altKey: boolean; metaKey: boolean }
/** Offsets in the session's body at `revision`. */
export type Placed = { anchor: number; head: number; revision: number }
export type HeldStep =
  | { kind: 'text'; text: string }
  /** `edits` is false for keys that only move or extend the selection. */
  | { kind: 'key'; stroke: KeyStroke; edits: boolean }
  | { kind: 'paste'; text: string; html: string; files: File[]; plain: boolean }
  | { kind: 'select'; at: Placed }
  /** A command; it returns false when it was refused. */
  | { kind: 'call'; run: () => boolean }
/** What a discarded queue held: its text, in order, and how many other edits it held. */
export type Discarded = { text: string; other: number }

export const HELD_LIMITS = { steps: 1000, bytes: 1024 * 1024 }

export interface HeldInput {
  readonly size: number
  /** Adds `step` after the others; false, adding nothing, when the queue would pass its limits. */
  push(step: HeldStep): boolean
  /** Adds `step` at `index`, past the limits too: it continues a step that already ran. */
  insert(index: number, step: HeldStep): void
  /** The step that runs next. */
  peek(): HeldStep | undefined
  /** Removes the step that ran. */
  shift(): void
  /** Records a session change made while steps are held. */
  changed(revision: number, edits: readonly RawEdit[]): void
  /** `at` mapped through the changes recorded after its revision. */
  place(at: Placed): RawSelection
  /** Empties the queue. */
  discard(): Discarded
}

const encoder = new TextEncoder()
const bytesOf = (step: HeldStep) => step.kind === 'text' ? encoder.encode(step.text).length
  : step.kind === 'paste' ? encoder.encode(step.text).length + encoder.encode(step.html).length : 0

export function createHeldInput(limits = HELD_LIMITS): HeldInput {
  const steps: HeldStep[] = [], log: { revision: number; edits: readonly RawEdit[] }[] = []
  let bytes = 0
  function clear() { steps.length = 0; log.length = 0; bytes = 0 }
  return {
    get size() { return steps.length },
    push(step) {
      const added = bytesOf(step), last = steps[steps.length - 1]
      if (bytes + added > limits.bytes) return false
      // Typing is one step per run of text; a drag is one selection.
      if (step.kind === 'text' && last?.kind === 'text') { last.text += step.text; bytes += added; return true }
      if (step.kind === 'select' && last?.kind === 'select') { steps[steps.length - 1] = step; return true }
      if (steps.length >= limits.steps) return false
      steps.push(step); bytes += added
      return true
    },
    insert(index, step) { steps.splice(index, 0, step); bytes += bytesOf(step) },
    peek: () => steps[0],
    shift() {
      const step = steps.shift()
      if (step) bytes -= bytesOf(step)
      if (!steps.length) clear()
    },
    changed(revision, edits) { if (steps.length) log.push({ revision, edits }) },
    place(at) {
      const forward = at.anchor <= at.head, collapsed = at.anchor === at.head
      let from = Math.min(at.anchor, at.head), to = Math.max(at.anchor, at.head)
      for (const change of log) {
        if (change.revision <= at.revision) continue
        from = mapRawOffset(from, change.edits, 'after')
        to = collapsed ? from : Math.max(from, mapRawOffset(to, change.edits, 'before'))
      }
      return { anchor: forward ? from : to, head: forward ? to : from, affinity: 'after' }
    },
    discard() {
      // Text on either side of another edit, such as Enter, reads as two words.
      let text = '', other = 0, separated = false
      for (const step of steps) {
        if (step.kind === 'text') {
          if (separated && text && !/\s$/.test(text) && !/^\s/.test(step.text)) text += ' '
          text += step.text; separated = false
        } else if (step.kind !== 'select' && (step.kind !== 'key' || step.edits)) { other++; separated = true }
      }
      clear()
      return { text, other }
    },
  }
}
