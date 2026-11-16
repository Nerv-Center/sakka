/**
 * Line-by-line comparison of two text sources.
 *
 * Every distinct line becomes one character, so the character diff of
 * @codemirror/merge compares whole lines and returns line indexes directly.
 * It has a time limit, so a rewrite of a very large source returns a coarser
 * result instead of blocking. It does not mark changed words inside a line.
 */
import { diff } from '@codemirror/merge'

export type DiffLine = { kind: 'same' | 'removed' | 'added'; text: string; oldLine: number | null; newLine: number | null }
export type DiffRow = DiffLine | { kind: 'fold'; count: number; lines: DiffLine[] }

// An empty string is zero lines, not one empty line.
const split = (source: string) => source === '' ? [] : source.split(/\r?\n/)

// Code units 1 to 0xFFFF without the surrogate range, which would pair up into other characters.
const SURROGATES = 0xE000 - 0xD800
export const MAX_DISTINCT_LINES = 0xFFFF - SURROGATES
const characterFor = (index: number) => String.fromCharCode(index + 1 < 0xD800 ? index + 1 : index + 1 + SURROGATES)

const mark = (kind: DiffLine['kind'], text: string, oldLine: number | null, newLine: number | null): DiffLine => ({ kind, text, oldLine, newLine })

/** Common leading and trailing lines are the same; the rest of the old side is removed, then the rest of the new side added. */
function plainDiff(old: string[], next: string[]): DiffLine[] {
  let head = 0
  while (head < old.length && head < next.length && old[head] === next[head]) head++
  let tail = 0
  while (tail < old.length - head && tail < next.length - head && old[old.length - 1 - tail] === next[next.length - 1 - tail]) tail++
  return [
    ...old.slice(0, head).map((text, index) => mark('same', text, index + 1, index + 1)),
    ...old.slice(head, old.length - tail).map((text, index) => mark('removed', text, head + index + 1, null)),
    ...next.slice(head, next.length - tail).map((text, index) => mark('added', text, null, head + index + 1)),
    ...old.slice(old.length - tail).map((text, index) => mark('same', text, old.length - tail + index + 1, next.length - tail + index + 1)),
  ]
}

/** `distinctLimit` exists so a test can reach the plain result without building tens of thousands of distinct lines. */
export function diffLines(before: string, after: string, options?: { timeoutMs?: number; distinctLimit?: number }): { lines: DiffLine[] } {
  const old = split(before), next = split(after)
  const codes = new Map<string, string>()
  const limit = options?.distinctLimit ?? MAX_DISTINCT_LINES
  for (const text of [...old, ...next]) {
    if (codes.has(text)) continue
    if (codes.size >= limit) return { lines: plainDiff(old, next) }
    codes.set(text, characterFor(codes.size))
  }
  const encode = (rows: string[]) => rows.map(text => codes.get(text)!).join('')
  const lines: DiffLine[] = []
  let oldLine = 0, newLine = 0
  const copySame = (untilOld: number) => {
    while (oldLine < untilOld) lines.push(mark('same', old[oldLine]!, ++oldLine, ++newLine))
  }
  for (const change of diff(encode(old), encode(next), { timeout: options?.timeoutMs ?? 1000 })) {
    copySame(change.fromA)
    for (; oldLine < change.toA; oldLine++) lines.push(mark('removed', old[oldLine]!, oldLine + 1, null))
    for (; newLine < change.toB; newLine++) lines.push(mark('added', next[newLine]!, null, newLine + 1))
  }
  copySame(old.length)
  return { lines }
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
