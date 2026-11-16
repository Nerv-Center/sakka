/**
 * Line-by-line comparison of two text sources.
 *
 * Uses the diff of @codemirror/merge, with a time limit so a rewrite of a very
 * large source returns a coarser result instead of blocking. It compares whole
 * lines only and does not mark changed words inside a line.
 */
import { Chunk } from '@codemirror/merge'
import { Text } from '@codemirror/state'

export type DiffLine = { kind: 'same' | 'removed' | 'added'; text: string; oldLine: number | null; newLine: number | null }
export type DiffRow = DiffLine | { kind: 'fold'; count: number; lines: DiffLine[] }

// An empty string is zero lines, not one empty line.
const split = (source: string) => source === '' ? [] : source.split(/\r?\n/)

/** Line numbers (1-based, inclusive) covered by a chunk side, or none when the side is empty. */
function lineRange(doc: Text, from: number, to: number, end: number): [number, number] | null {
  if (from >= to) return null
  return [doc.lineAt(from).number, doc.lineAt(Math.min(Math.max(end, from), doc.length)).number]
}

export function diffLines(before: string, after: string, options?: { timeoutMs?: number }): { lines: DiffLine[]; precise: boolean } {
  const old = split(before), next = split(after)
  if (old.length === 0 || next.length === 0) {
    return {
      precise: true,
      lines: [
        ...old.map((text, index): DiffLine => ({ kind: 'removed', text, oldLine: index + 1, newLine: null })),
        ...next.map((text, index): DiffLine => ({ kind: 'added', text, oldLine: null, newLine: index + 1 })),
      ],
    }
  }
  // A closing line break on both sides, so a last line that gains a successor is not reported as changed.
  const a = Text.of([...old, '']), b = Text.of([...next, ''])
  const chunks = Chunk.build(a, b, { timeout: options?.timeoutMs ?? 1000 })
  const lines: DiffLine[] = []
  let oldLine = 1, newLine = 1
  const copySame = (untilOld: number) => {
    while (oldLine < untilOld) lines.push({ kind: 'same', text: old[oldLine - 1]!, oldLine: oldLine++, newLine: newLine++ })
  }
  for (const chunk of chunks) {
    const removed = lineRange(a, chunk.fromA, chunk.toA, chunk.endA)
    const added = lineRange(b, chunk.fromB, chunk.toB, chunk.endB)
    copySame(removed ? removed[0] : a.lineAt(Math.min(chunk.fromA, a.length)).number)
    if (removed) for (; oldLine <= removed[1]; oldLine++) lines.push({ kind: 'removed', text: old[oldLine - 1]!, oldLine, newLine: null })
    if (added) for (; newLine <= added[1]; newLine++) lines.push({ kind: 'added', text: next[newLine - 1]!, oldLine: null, newLine })
  }
  copySame(old.length + 1)
  return { lines, precise: chunks.every(chunk => chunk.precise) }
}

/** Keeps `context` unchanged lines next to each change and folds a longer run when it hides at least `minFold` lines. */
export function foldUnchanged(lines: DiffLine[], context = 2, minFold = 3): DiffRow[] {
  const rows: DiffRow[] = []
  let index = 0
  while (index < lines.length) {
    if (lines[index]!.kind !== 'same') { rows.push(lines[index++]!); continue }
    let end = index
    while (end < lines.length && lines[end]!.kind === 'same') end++
    const keepBefore = index === 0 ? 0 : context, keepAfter = end === lines.length ? 0 : context
    const hidden = end - index - keepBefore - keepAfter
    if (hidden >= minFold) {
      rows.push(...lines.slice(index, index + keepBefore))
      rows.push({ kind: 'fold', count: hidden, lines: lines.slice(index + keepBefore, end - keepAfter) })
      rows.push(...lines.slice(end - keepAfter, end))
    } else rows.push(...lines.slice(index, end))
    index = end
  }
  return rows
}

/** Unchanged lines appear on both sides; a removed run is paired row by row with the added run after it. */
export function sideBySide(lines: DiffLine[]): { left: DiffLine | null; right: DiffLine | null }[] {
  const rows: { left: DiffLine | null; right: DiffLine | null }[] = []
  let index = 0
  while (index < lines.length) {
    const line = lines[index]!
    if (line.kind === 'same') { rows.push({ left: line, right: line }); index++; continue }
    const removed: DiffLine[] = [], added: DiffLine[] = []
    while (lines[index]?.kind === 'removed') removed.push(lines[index++]!)
    while (lines[index]?.kind === 'added') added.push(lines[index++]!)
    for (let row = 0; row < Math.max(removed.length, added.length); row++) rows.push({ left: removed[row] ?? null, right: added[row] ?? null })
  }
  return rows
}
