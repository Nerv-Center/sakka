import { describe, expect, it } from 'vitest'
import { gluesMarker } from './marker-guard'
import { inlineNodes } from './projection'
import { projectionFixture } from './test-projections'
import type { RawEdit } from './types'

const encoder = new TextEncoder(), decoder = new TextDecoder()
/** Whether the edit `[from, to)` writing `insert` into the named fixture would glue a kept marker. */
function glues(name: string, from: number, to: number, insert: string): boolean {
  const { body, projection } = projectionFixture(name)
  const expected = decoder.decode(encoder.encode(body).subarray(from, to))
  const edits: RawEdit[] = [{ range: { from, to }, expected, insert }]
  return gluesMarker(projection, body, edits)
}
/** The marks the parser reads in the named fixture's body. */
const marks = (name: string) => [...new Set(projectionFixture(name).projection.nodes.flatMap(node => node.kind === 'editable'
  ? inlineNodes(node).flatMap(child => child.kind === 'text' ? child.marks.map(mark => mark.kind) : []) : []))].sort()

describe('a kept bold or emphasis marker next to an edit', () => {
  it('refuses an edit that leaves a kept marker between two word characters', () => {
    // `*b*c`, `*b*xc`, `c*b*`, `Word*bold*`, `a*c*`, `*bold*word`, `*bold*x`, `*bold*x\n\nD`.
    const refused: [string, number, number, string][] = [
      ['short-bold-then-word', 3, 4, ''], ['short-bold-then-word', 3, 4, 'x'], ['word-before-short-bold', 1, 2, ''],
      ['paragraph-then-bold', 4, 6, ''], ['bold-runs-after-word', 1, 7, ''], ['bold-then-paragraph', 6, 8, ''],
      ['bold-word', 6, 6, 'x'], ['bold-word', 6, 6, 'x\n\nD'], ['bold-word', 0, 0, 'D'],
    ]
    for (const [name, from, to, insert] of refused) expect(glues(name, from, to, insert), `${name} [${from}, ${to}) ${JSON.stringify(insert)}`).toBe(true)
  })

  it('accepts a bracket, CJK or an escape next to the marker, as Typst does', () => {
    const accepted: [string, number, number, string, string][] = [
      ['short-bold-then-word', 3, 4, '(', 'bold-then-bracket'],
      ['short-bold-then-word', 3, 4, '漢', 'bold-then-cjk'],
      ['short-bold-then-word', 3, 4, '\\#', 'bold-then-escape'],
      ['short-cjk-bold-then-word', 5, 6, '', 'cjk-bold-joined'],
      ['short-escaped-bold-then-word', 4, 5, '', 'escaped-bold-joined'],
      ['bold-around-emphasis', 0, 0, 'D', 'letter-before-nested-marks'],
      ['bold-around-emphasis', 5, 5, 'D', 'nested-marks-before-letter'],
    ]
    for (const [name, from, to, insert, result] of accepted) {
      expect(glues(name, from, to, insert), `${name} [${from}, ${to}) ${JSON.stringify(insert)}`).toBe(false)
      // The parser still reads the marker as one.
      expect(marks(result)).toEqual(marks(name))
    }
  })

  it('refuses an edit just inside bold that leaves its marker between two letters', () => {
    // `x*b)*` and `*(b*x`: the parser reads neither marker as one.
    expect(glues('letter-then-bracketed-bold', 2, 3, '')).toBe(true)
    expect(glues('bracketed-bold-then-letter', 3, 4, '')).toBe(true)
    expect(marks('opener-glued-inside')).toEqual([])
    expect(marks('closer-glued-inside')).toEqual([])
  })

  it('accepts an edit just inside bold that keeps its marker a marker', () => {
    // `y *x(b)*`: a space before the opener.
    expect(glues('word-space-bracketed-bold', 3, 3, 'x')).toBe(false)
    expect(marks('typed-inside-bracketed-bold')).toEqual(['strong'])
    // `x*)*`: deleting `(b` leaves `)` after the opener, which is not a word character.
    expect(glues('letter-then-bracketed-bold', 2, 4, '')).toBe(false)
    expect(marks('bracket-left-in-bold')).toEqual(['strong'])
  })

  it('reads the neighbour from a touching edit', () => {
    // Deleting the space and inserting a letter right after it are two edits that meet at the closer's side.
    const { body, projection } = projectionFixture('short-bold-then-word')
    const edits: RawEdit[] = [{ range: { from: 3, to: 4 }, expected: ' ', insert: '' }, { range: { from: 4, to: 4 }, expected: '', insert: 'x' }]
    expect(gluesMarker(projection, body, edits)).toBe(true)
    expect(gluesMarker(projection, body, [edits[0]!, { ...edits[1]!, insert: '(' }])).toBe(false)
  })
})
