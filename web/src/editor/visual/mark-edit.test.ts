import { describe, expect, it } from 'vitest'
import { markState, planMarkEdit, type MarkEdit } from './mark-edit'
import { inlineNodes } from './projection'
import { createSourceSession } from './source-session'
import { flattenTables } from './table-projection'
import { projectionFixture, runsMatchBody } from './test-projections'
import type { DocumentDraft, EditRejected, SourceSession } from './document-types'
import type { RangePlan } from './range-edit'
import type { EditableNode, Projection } from './types'

const bytes = (value: string) => new TextEncoder().encode(value).length
function session(body: string): SourceSession {
  const document: DocumentDraft = { body, frontmatter: { raw: '# keep', bodySeparator: '\n\n' }, tableSources: [],
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
  return createSourceSession(document)
}
function markEdit(from: number, to: number, action: MarkEdit['action'], mark: MarkEdit['mark'] = 'strong'): MarkEdit {
  return { from, to, mark, action, selection: { anchor: from, head: to, affinity: 'after' }, historyGroup: 'mark' }
}
function plan(name: string, edit: MarkEdit): RangePlan | EditRejected {
  const { body, projection } = projectionFixture(name)
  return planMarkEdit(projection, edit, session(body).snapshot())
}
/** Every node's runs, breaks and opaque children with their ranges and marks, tables flattened to cells. */
function structure(projection: Projection) {
  return flattenTables(projection).projection.nodes.map(node => node.kind !== 'editable' ? { opaque: node.range } : {
    range: node.range, text: node.text,
    children: inlineNodes(node).filter(child => child.kind !== 'text' || child.text).map(child => child.kind !== 'text' ? { kind: child.kind, range: child.range }
      : { text: child.text, range: child.range, marks: child.marks.map(mark => ({ kind: mark.kind, range: mark.range, contentRange: mark.contentRange })) }),
  })
}

type Case = { name: string; source: string; from: number; to: number; action: MarkEdit['action']; mark?: MarkEdit['mark']; result: string; body: string }
const cases: Case[] = [
  { name: 'bolds a selection across a plain and an italic run', source: 'italic-in-paragraph', from: 0, to: 6, action: 'toggle', result: 'bold-across-italic', body: '*ab *_*cd*_ ef' },
  { name: 'bolds across two paragraphs', source: 'one-and-two', from: 0, to: 8, action: 'toggle', result: 'bold-one-and-two', body: '*one*\n\n*two*' },
  { name: 'italicises across two paragraphs', source: 'one-and-two', from: 0, to: 8, action: 'toggle', mark: 'emphasis', result: 'italic-one-and-two', body: '_one_\n\n_two_' },
  { name: 'merges neighbouring bold pairs', source: 'bold-pair-around-word', from: 1, to: 8, action: 'add', result: 'bold-pair-merged', body: '*a b c*' },
  { name: 'toggles bold off when all of the selection is bold', source: 'bold-words', from: 1, to: 6, action: 'toggle', result: 'plain-words', body: 'a b' },
  { name: 'unbolds the end of a bold run by splitting it', source: 'bold-phrase', from: 5, to: 8, action: 'remove', result: 'bold-phrase-split', body: '*abc *def' },
  { name: 'bolds inside Han text', source: 'han-text', from: 3, to: 6, action: 'toggle', result: 'han-bold', body: '中*文*字' },
  { name: 'escapes a slash before new bold', source: 'slash-before-word', from: 2, to: 4, action: 'toggle', result: 'bold-slash-before', body: 'x *\\/a* y' },
  { name: 'escapes a slash after new bold', source: 'slash-after-word', from: 2, to: 4, action: 'toggle', result: 'bold-slash-after', body: 'x *a\\/* y' },
  { name: 'escapes an underscore next to new bold', source: 'underscore-in-word', from: 2, to: 4, action: 'toggle', result: 'bold-underscore-in-word', body: 'x *a\\_*b y' },
  { name: 'bolds a table cell', source: 'table-after-paragraph', from: 23, to: 24, action: 'toggle', result: 'table-cell-bold', body: 'a\n\n#table(columns: 1, [*b*])' },
  { name: 'keeps a bracket pair inside new bold as it is', source: 'brackets-in-paragraph', from: 2, to: 7, action: 'toggle', result: 'bold-around-brackets', body: 'x *[a] y*' },
  { name: 'escapes a bracket pair that new bold splits at its end', source: 'brackets-in-paragraph', from: 3, to: 7, action: 'toggle', result: 'bold-splitting-brackets-end', body: 'x \\[*a\\] y*' },
  { name: 'escapes a bracket pair that new bold splits at its start', source: 'brackets-in-paragraph', from: 0, to: 3, action: 'toggle', result: 'bold-splitting-brackets-start', body: '*x \\[*a\\] y' },
  { name: 'leaves a comma after new bold as it is', source: 'comma-after-word', from: 6, to: 11, action: 'toggle', result: 'bold-before-comma', body: 'Hello *world*, then' },
  { name: 'leaves parentheses around new bold as they are', source: 'parenthesised-word', from: 1, to: 5, action: 'toggle', result: 'bold-in-parentheses', body: '(*more*).' },
  { name: 'bolds both sides of a forced line break', source: 'forced-break-paragraph', from: 0, to: 9, action: 'toggle', result: 'bold-around-forced-break', body: '*one *\\\n*two*' },
  { name: 'escapes an enum period that removing bold exposes', source: 'bold-enum-text', from: 1, to: 5, action: 'toggle', result: 'enum-text-escaped', body: '1\\. x' },
  { name: 'escapes a list marker that removing bold exposes', source: 'bold-list-text', from: 1, to: 4, action: 'toggle', result: 'list-text-escaped', body: '\\- x' },
  { name: 'escapes a less-than before new italic', source: 'less-than-before-parentheses', from: 3, to: 6, action: 'toggle', mark: 'emphasis', result: 'italic-after-less-than', body: 'x \\<_(y)_ z' },
  { name: 'escapes an at sign before new italic', source: 'at-before-parentheses', from: 3, to: 6, action: 'toggle', mark: 'emphasis', result: 'italic-after-at', body: 'x \\@_(y)_ z' },
  { name: 'escapes any other mark next to new italic', source: 'plus-before-parentheses', from: 3, to: 6, action: 'toggle', mark: 'emphasis', result: 'italic-after-plus', body: 'x \\+_(y)_ z' },
  { name: 'escapes brackets that removing bold leaves after a link', source: 'link-then-bold-brackets', from: 22, to: 25, action: 'toggle', result: 'link-then-escaped-brackets', body: '#link("https://x")[a]\\[b\\]' },
  { name: 'escapes a hyphen before a digit after new bold', source: 'hyphen-digit-after-word', from: 0, to: 1, action: 'toggle', result: 'bold-before-hyphen-digit', body: '*x*\\-1 y' },
  { name: 'escapes a hyphen before a digit inside new bold', source: 'hyphen-digit-in-word', from: 1, to: 3, action: 'toggle', result: 'bold-hyphen-digit', body: 'a*\\-1* y' },
  { name: 'escapes a hyphen before a digit after new italic', source: 'digit-range', from: 0, to: 1, action: 'toggle', mark: 'emphasis', result: 'italic-before-digit-range', body: '_3_\\-5' },
  { name: 'leaves a hyphen before a letter as it is', source: 'hyphenated-word', from: 0, to: 3, action: 'toggle', result: 'bold-before-hyphen-word', body: '*foo*-bar' },
  { name: 'escapes the partner of a bracket that removing bold escapes', source: 'brackets-then-bold', from: 4, to: 5, action: 'toggle', result: 'escaped-brackets-then-text', body: '\\[a\\]b' },
]
function check(entry: Case): RangePlan {
  const { body, projection } = projectionFixture(entry.source), owner = session(body)
  const result = planMarkEdit(projection, markEdit(entry.from, entry.to, entry.action, entry.mark), owner.snapshot())
  if ('kind' in result) throw new Error(`${entry.name}: rejected ${result.code}`)
  const applied = owner.transact(result.transaction)
  if (applied.kind !== 'applied') throw new Error(`${entry.name}: transaction rejected ${applied.code}`)
  expect(applied.document.body).toBe(entry.body)
  const parsed = projectionFixture(entry.result)
  expect(parsed.body).toBe(entry.body)
  expect(structure(result.projection)).toEqual(structure(parsed.projection))
  expect(result.projection.byteLength).toBe(bytes(entry.body))
  expect(runsMatchBody(result.projection, entry.body)).toBe(true)
  return result
}

describe('bold and italic across runs and paragraphs', () => {
  for (const entry of cases) it(entry.name, () => { check(entry) })

  it('keeps the display of a slash next to new bold', () => {
    for (const entry of cases.filter(item => item.source.startsWith('slash'))) {
      expect((check(entry).projection.nodes[0] as EditableNode).text).toBe(entry.source === 'slash-before-word' ? 'x /a y' : 'x a/ y')
    }
  })

  it('keeps the selected text selected and marks the edited blocks as locally built', () => {
    const bolded = check(cases[0]!)
    expect(bolded.transaction).toMatchObject({ baseRevision: 0, origin: 'visual', historyGroup: 'mark',
      selection: { anchor: 0, head: 6 }, selectionAfter: { anchor: 1, head: 9 } })
    expect(bolded.projection.revision).toBe(1)
    expect(bolded.projection.nodes[0]).toMatchObject({ structuralRevision: 0 })
    // The escaped slash starts the selection, before its backslash.
    expect(check(cases[7]!).transaction.selectionAfter).toMatchObject({ anchor: 3, head: 6 })
  })

  it('reports whether a range is all, some or none of a mark', () => {
    const pair = projectionFixture('bold-pair-around-word').projection
    expect(markState(pair, 1, 8, 'strong')).toBe('some')
    expect(markState(pair, 1, 2, 'strong')).toBe('all')
    expect(markState(pair, 3, 6, 'strong')).toBe('none')
    expect(markState(pair, 1, 8, 'emphasis')).toBe('none')
    // A space between two bold words counts as neither.
    expect(markState(projectionFixture('bold-words').projection, 1, 6, 'strong')).toBe('all')
  })

  it('refuses a delimiter inside a word', () => {
    expect(plan('plain-word', markEdit(1, 2, 'toggle'))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it("refuses a removal that leaves another mark's delimiter inside a word", () => {
    // "_a_b": the italic closer would sit between two letters and become text.
    expect(plan('italic-then-bold', markEdit(4, 5, 'remove'))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses new bold around a bracket with no partner', () => {
    // A lone `[` moved into a span would leave any later top-level `]`, such as one in the next
    // paragraph, without its partner, so the move is refused even when no `]` follows.
    expect(plan('open-bracket-in-paragraph', markEdit(2, 5, 'toggle'))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses escaping a bracket whose partner is in another paragraph', () => {
    // Typst pairs `[y` with the `]` after the paragraph break; escaping only `[` leaves that `]` unmatched.
    expect(plan('bold-then-bracket-across-paragraphs', markEdit(1, 2, 'toggle'))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a selection that holds code', () => {
    expect(plan('code-span-in-paragraph', markEdit(0, 8, 'toggle'))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a block that holds a comment', () => {
    expect(plan('comment-before-separator', markEdit(0, 5, 'toggle'))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
    expect(plan('inline-box-holding-comment', markEdit(0, 22, 'toggle'))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a comment touching the selection', () => {
    const { body, projection } = projectionFixture('comment-before-separator')
    const allowed = structuredClone(projection)
    delete (allowed.nodes[0] as EditableNode).capabilities
    // A closer before `//` would write `*//`, which starts with a block comment's end.
    expect(planMarkEdit(allowed, markEdit(0, 6, 'add'), session(body).snapshot())).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses an empty selection', () => {
    expect(plan('plain-word', markEdit(1, 1, 'toggle'))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a stale projection, a locally built block and source mode', () => {
    const { body, projection } = projectionFixture('one-and-two')
    const owner = session(body)
    expect(planMarkEdit({ ...projection, revision: 1 }, markEdit(0, 8, 'add'), owner.snapshot())).toMatchObject({ kind: 'rejected', code: 'stale_revision' })
    const stale = structuredClone(projection)
    ;(stale.nodes[2] as EditableNode).structuralRevision = 7
    expect(planMarkEdit(stale, markEdit(0, 8, 'add'), owner.snapshot())).toMatchObject({ kind: 'rejected', code: 'stale_revision' })
    expect(planMarkEdit({ ...projection, mode: 'source' }, markEdit(0, 8, 'add'), owner.snapshot())).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('applies a second edit to its own local result', () => {
    const { body, projection } = projectionFixture('one-and-two'), owner = session(body)
    const first = planMarkEdit(projection, markEdit(0, 8, 'add'), owner.snapshot()) as RangePlan
    const applied = owner.transact(first.transaction)
    expect(applied.kind).toBe('applied')
    // A parse of the result clears the local structural revision; the local runs are what it proves.
    const parsed: Projection = { ...first.projection, nodes: first.projection.nodes.map(node => node.kind === 'editable' ? { ...node, structuralRevision: undefined } : node) }
    const second = planMarkEdit(parsed, markEdit(1, 11, 'toggle'), owner.snapshot())
    if ('kind' in second) throw new Error(`rejected ${second.code}`)
    expect(owner.transact(second.transaction)).toMatchObject({ kind: 'applied', document: { body: 'one\n\ntwo' } })
    expect(runsMatchBody(second.projection, 'one\n\ntwo')).toBe(true)
  })
})
