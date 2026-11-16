import { expect, it } from 'vitest'
import { diffLines, foldUnchanged, MAX_DISTINCT_LINES, sideBySide, type DiffLine } from './line-diff'

const summary = (lines: DiffLine[]) => lines.map(line => `${line.kind} ${line.text} ${line.oldLine}/${line.newLine}`)

it('marks a changed line as removed then added with both line numbers', () => {
  expect(summary(diffLines('a\nb\nc', 'a\nB\nc').lines)).toEqual(['same a 1/1', 'removed b 2/null', 'added B null/2', 'same c 3/3'])
})

it('keeps every line when blank lines sit next to a change', () => {
  const { lines } = diffLines('\na', '\n\na')
  expect(summary(lines).filter(row => row.startsWith('same') || row.startsWith('added'))).toHaveLength(3)
  expect(lines.filter(line => line.newLine !== null).map(line => line.newLine)).toEqual([1, 2, 3])
  expect(lines.filter(line => line.oldLine !== null).map(line => line.oldLine)).toEqual([1, 2])
  expect(lines.filter(line => line.kind === 'added')).toHaveLength(1)
})

// Small fixed generator so a failing case can be reproduced from its number.
function random(seed: number) { return () => { seed = (seed * 1664525 + 1013904223) >>> 0; return seed / 2 ** 32 } }
const alphabet = ['', '', 'a', 'b', 'c', '- item', '== heading', '#figure(x)']

function randomCase(index: number) {
  const next = random(index + 1), pick = (n: number) => Math.floor(next() * n)
  const old = Array.from({ length: 1 + pick(60) }, () => alphabet[pick(alphabet.length)]!)
  const edited = [...old]
  for (let edit = 1 + pick(4); edit > 0; edit--) {
    const at = pick(edited.length + 1), line = alphabet[pick(alphabet.length)]!
    const kind = pick(3)
    if (kind === 0) edited.splice(at, 0, line)
    else if (edited.length > 1 && at < edited.length && kind === 1) edited.splice(at, 1)
    else if (at < edited.length) edited[at] = line
  }
  return { old, edited }
}

it('reproduces both sides exactly for random edits with blank lines', () => {
  const failures: number[] = []
  for (let index = 0; index < 400; index++) {
    const { old, edited } = randomCase(index)
    const { lines } = diffLines(old.join('\n'), edited.join('\n'))
    const oldSide = lines.filter(line => line.kind !== 'added'), newSide = lines.filter(line => line.kind !== 'removed')
    const ok = oldSide.map(line => line.text).join('|') === old.join('|')
      && newSide.map(line => line.text).join('|') === edited.join('|')
      && oldSide.every((line, at) => line.oldLine === at + 1) && newSide.every((line, at) => line.newLine === at + 1)
      && lines.every(line => line.kind !== 'same' || (old[line.oldLine! - 1] === line.text && edited[line.newLine! - 1] === line.text))
    if (!ok) failures.push(index)
  }
  expect(failures, `${failures.length} of 400 cases failed`).toEqual([])
})

it('falls back to the plain result when there are too many distinct lines', () => {
  const rows = ['top', 'a', 'x', 'b', 'bottom'], other = ['top', 'c', 'x', 'd', 'bottom']
  const { lines } = diffLines(rows.join('\n'), other.join('\n'), { distinctLimit: 4 })
  expect(summary(lines)).toEqual(['same top 1/1', 'removed a 2/null', 'removed x 3/null', 'removed b 4/null',
    'added c null/2', 'added x null/3', 'added d null/4', 'same bottom 5/5'])
})

it('treats an empty side as no lines', () => {
  expect(summary(diffLines('', 'x\ny').lines)).toEqual(['added x null/1', 'added y null/2'])
  expect(summary(diffLines('x\ny', '').lines)).toEqual(['removed x 1/null', 'removed y 2/null'])
  expect(diffLines('', '').lines).toEqual([])
})

it('treats CRLF and LF lines as equal', () => {
  expect(summary(diffLines('a\r\nb', 'a\nb').lines)).toEqual(['same a 1/1', 'same b 2/2'])
})

it('keeps a trailing line break change visible', () => {
  expect(summary(diffLines('a', 'a\nb').lines)).toEqual(['same a 1/1', 'added b null/2'])
})

it('folds unchanged runs outside the context', () => {
  const before = Array.from({ length: 20 }, (_, index) => `line ${index + 1}`)
  const after = before.map((text, index) => index === 9 ? 'changed' : text)
  const rows = foldUnchanged(diffLines(before.join('\n'), after.join('\n')).lines)
  expect(rows.map(row => row.kind === 'fold' ? `fold ${row.count}` : `${row.kind} ${row.text}`)).toEqual([
    'fold 7', 'same line 8', 'same line 9', 'removed line 10', 'added changed', 'same line 11', 'same line 12', 'fold 8'])
  const fold = rows[0]!
  expect(fold.kind === 'fold' && fold.lines).toHaveLength(7)
})

it('does not fold a run shorter than the minimum', () => {
  const lines = diffLines('a\nb\nc\nd\ne', 'X\nb\nc\nd\ne').lines
  expect(foldUnchanged(lines).every(row => row.kind !== 'fold')).toBe(true)
})

it('returns within the timeout on a 20,000-line rewrite', () => {
  const before = Array.from({ length: 20_000 }, (_, index) => `old ${index}`)
  const after = Array.from({ length: 20_000 }, (_, index) => `new ${index}`)
  const start = performance.now()
  const { lines } = diffLines(before.join('\n'), after.join('\n'), { timeoutMs: 200 })
  const elapsed = performance.now() - start
  expect(elapsed).toBeLessThan(2000)
  expect(lines.some(line => line.kind === 'same')).toBe(false)
  expect(new Set([...before, ...after]).size).toBeLessThan(MAX_DISTINCT_LINES)
  const removed = lines.filter(line => line.kind !== 'added'), added = lines.filter(line => line.kind !== 'removed')
  expect(removed.map(line => line.oldLine)).toEqual(before.map((_, index) => index + 1))
  expect(added.map(line => line.newLine)).toEqual(after.map((_, index) => index + 1))
})

it('pairs removed and added runs side by side', () => {
  const rows = sideBySide(diffLines('a\nb\nc\nd', 'a\nB\nC\nD\ne').lines)
  expect(rows.map(row => [row.left?.text ?? null, row.right?.text ?? null])).toEqual([
    ['a', 'a'], ['b', 'B'], ['c', 'C'], ['d', 'D'], [null, 'e']])
  expect(rows[1]!.left!.kind).toBe('removed')
  expect(rows[1]!.right!.kind).toBe('added')
})
