import { describe, expect, it } from 'vitest'
import { planRangeEdit, type RangeEdit, type RangePlan } from './range-edit'
import { createSourceSession } from './source-session'
import { projectionFixture, runsMatchBody } from './test-projections'
import type { InlineRun } from './clipboard'
import type { DocumentDraft, EditRejected, SourceSession } from './document-types'
import type { EditableNode, LiteralRun, Projection } from './types'

const bytes = (value: string) => new TextEncoder().encode(value).length
const text = (value: string): InlineRun => ({ kind: 'text', text: value })
function session(body: string): SourceSession {
  const document: DocumentDraft = { body, frontmatter: { raw: '# keep', bodySeparator: '\n\n' }, tableSources: [],
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
  return createSourceSession(document)
}
function rangeEdit(from: number, to: number, content: InlineRun[] = []): RangeEdit {
  return { from, to, content, selection: { anchor: from, head: to, affinity: 'after' }, historyGroup: 'range' }
}
function plan(projection: Projection, body: string, edit: RangeEdit): RangePlan | EditRejected {
  return planRangeEdit(projection, edit, session(body).snapshot())
}
/**
 * Nodes as `[role, text]`. The parser writes each blank-line separator as an opaque
 * `unsupported_syntax` node and the local projection as `paragraph_separator`; both
 * compare as one separator.
 */
function shape(projection: Projection, body: string): [string, string][] {
  const raw = new TextEncoder().encode(body), decoder = new TextDecoder()
  return projection.nodes.map(node => {
    if (node.kind === 'editable') return [node.role ?? 'paragraph', node.text]
    const blank = /^[ \t]*(\r\n|\r|\n)[ \t]*(\r\n|\r|\n)[ \t]*$/.test(decoder.decode(raw.subarray(node.range.from, node.range.to)))
    if (node.reason === 'paragraph_separator' || node.reason === 'unsupported_syntax' && blank) return ['separator', '']
    return ['opaque', node.reason]
  })
}
const display = (projection: Projection) => projection.nodes.map(node => node.kind === 'editable' ? node.text : '').join('\n')

type Case = { name: string; source: string; from: number; to: number; content: InlineRun[]; result: string; body: string }
const cases: Case[] = [
  { name: 'joins a paragraph to the one above', source: 'two-paragraphs', from: 5, to: 7, content: [], result: 'joined-paragraphs', body: 'FirstSecond' },
  { name: 'joins a list item to the previous item', source: 'two-list-items', from: 3, to: 6, content: [], result: 'joined-list-items', body: '- ab' },
  { name: 'keeps the heading role of the upper block', source: 'heading-and-paragraph', from: 7, to: 9, content: [], result: 'joined-heading', body: '= Titlebody' },
  { name: 'moves the quote closer when a paragraph joins a quote', source: 'quote-and-paragraph', from: 8, to: 11, content: [], result: 'joined-quote', body: '#quote[ab]' },
  { name: 'drops the quote wrapper when a quote joins a paragraph above', source: 'paragraph-and-quote', from: 1, to: 10, content: [], result: 'joined-quote-into-paragraph', body: 'ab' },
  { name: 'replaces a selection across three paragraphs', source: 'three-paragraphs', from: 1, to: 12, content: [text('X')], result: 'three-paragraphs-replaced', body: 'OXree' },
  { name: 'closes and reopens bold around a cross-paragraph edit', source: 'bold-in-two-paragraphs', from: 5, to: 17, content: [text('Q')], result: 'bold-reopened-across-paragraphs', body: 'a *boQ**re* z' },
  { name: 'drops pasted bold inside bold that is already open', source: 'bold-in-two-paragraphs', from: 5, to: 17, content: [{ kind: 'strong', children: [text('Q')] }], result: 'bold-reopened-across-paragraphs', body: 'a *boQ**re* z' },
  { name: 'deletes across a bold boundary inside one paragraph', source: 'bold-in-paragraph', from: 3, to: 5, content: [], result: 'bold-start-deleted', body: 'ab *d* ef' },
  // The parser folds both separators into the block's opaque node; the block itself is `#custom[x]`.
  { name: 'deletes a whole Typst block and one separator', source: 'typst-block-between-paragraphs', from: 3, to: 13, content: [], result: 'typst-block-deleted', body: 'a\n\nb' },
  { name: 'writes the quote closer again when a quote joins a Typst block below', source: 'quote-and-typst-block', from: 8, to: 21, content: [], result: 'quote-and-paragraph', body: '#quote[a]\n\nb' },
  { name: 'keeps the list marker when the edit starts in a Typst block', source: 'typst-block-and-list-item', from: 0, to: 16, content: [], result: 'list-item-after-deletion', body: '- c' },
  { name: 'deletes a selection that contains a Typst block holding a link', source: 'typst-block-holding-link', from: 2, to: 42, content: [], result: 'typst-block-holding-link-deleted', body: 'Fiond' },
  { name: 'deletes a selection that contains an inline box holding a comment', source: 'inline-box-holding-comment', from: 1, to: 21, content: [], result: 'inline-box-deleted', body: 'af' },
  { name: 'escapes a retained period that a join leaves ending an enum marker', source: 'digit-and-period-paragraphs', from: 1, to: 5, content: [], result: 'digits-joined-before-period', body: '13\\. x' },
  { name: 'escapes a typed period that would end an enum marker', source: 'digit-and-period-paragraphs', from: 1, to: 3, content: [text('. ')], result: 'period-typed-after-digit', body: '1\\. a 3. x' },
  { name: 'keeps a blank at a line start from making a list item', source: 'marker-after-line-start', from: 3, to: 5, content: [], result: 'marker-kept-off-line-start', body: 'ab\n\\u{20}- x' },
  { name: 'keeps a blank at the body start from making an enum item', source: 'enum-after-first-word', from: 0, to: 3, content: [], result: 'enum-kept-off-body-start', body: '\\u{20}1. x' },
  { name: 'keeps two blanks at a line start from making a list item', source: 'two-spaces-before-marker', from: 3, to: 5, content: [], result: 'marker-kept-off-line-start', body: 'ab\n\\u{20}- x' },
  { name: 'keeps a tab at a line start from making a list item', source: 'tab-before-marker', from: 3, to: 5, content: [], result: 'marker-kept-off-line-start', body: 'ab\n\\u{20}- x' },
  { name: 'keeps two blanks at the body start from making an enum item', source: 'two-spaces-before-enum', from: 0, to: 3, content: [], result: 'enum-kept-off-body-start', body: '\\u{20}1. x' },
  { name: 'keeps a line break at a line start from ending the paragraph', source: 'newline-after-deleted-word', from: 3, to: 5, content: [], result: 'blank-kept-off-line-start', body: 'ab\n\\u{20}ef' },
  { name: 'closes a link written with its content inside the parentheses', source: 'link-with-content-argument', from: 23, to: 32, content: [], result: 'link-with-content-argument-joined', body: 'a #link("https://x", [a])e' },
  // A kept `*` next to a space or a bracket is still a delimiter to Typst.
  { name: 'types text after a space behind bold text', source: 'bold-word', from: 6, to: 6, content: [text(' x')], result: 'typed-after-bold-with-space', body: '*bold* x' },
  { name: 'joins a paragraph onto bold text that starts with a bracket', source: 'paragraph-then-bold-bracket', from: 4, to: 6, content: [], result: 'joined-before-bold-bracket', body: 'Word*(x)*' },
  { name: 'joins bold text onto a paragraph that starts with a bracket', source: 'bold-then-bracket-paragraph', from: 6, to: 8, content: [], result: 'joined-bold-and-bracket', body: '*bold*\\(word)' },
  { name: 'escapes a retained slash next to a written delimiter', source: 'bold-before-slash', from: 4, to: 7, content: [], result: 'bold-joined-at-slash', body: 'x *a*\\/cd' },
]
function check(entry: Case): RangePlan {
  const { body, projection } = projectionFixture(entry.source), owner = session(body)
  const result = planRangeEdit(projection, rangeEdit(entry.from, entry.to, entry.content), owner.snapshot())
  if ('kind' in result) throw new Error(`${entry.name}: rejected ${result.code}`)
  const applied = owner.transact(result.transaction)
  if (applied.kind !== 'applied') throw new Error(`${entry.name}: transaction rejected ${applied.code}`)
  expect(applied.document.body).toBe(entry.body)
  const parsed = projectionFixture(entry.result)
  expect(parsed.body).toBe(entry.body)
  expect(shape(result.projection, entry.body)).toEqual(shape(parsed.projection, entry.body))
  expect(display(result.projection)).toBe(display(parsed.projection))
  expect(result.projection.byteLength).toBe(bytes(entry.body))
  expect(runsMatchBody(result.projection, entry.body)).toBe(true)
  return result
}

describe('range edits across runs and paragraphs', () => {
  for (const entry of cases) it(entry.name, () => { check(entry) })

  it('puts the caret after the content and marks the merged block as locally built', () => {
    const joined = check(cases[0]!)
    expect(joined.transaction).toMatchObject({ baseRevision: 0, origin: 'visual', historyGroup: 'range',
      selection: { anchor: 5, head: 7 }, selectionAfter: { anchor: 5, head: 5 } })
    expect(check(cases[5]!).transaction.selectionAfter).toMatchObject({ anchor: 2, head: 2 })
    // Before the closer written after the content.
    expect(check(cases[6]!).transaction.selectionAfter).toMatchObject({ anchor: 6, head: 6 })
    expect(joined.projection.nodes[0]).toMatchObject({ structuralRevision: 0 })
    expect(joined.projection.revision).toBe(1)
  })

  it('keeps the display of a retained slash', () => {
    const result = check(cases.at(-1)!)
    expect(result.projection.nodes[0]).toMatchObject({ text: 'x a/cd' })
  })

  it('refuses a delimiter inside a word', () => {
    const { body, projection } = projectionFixture('bold-in-paragraph')
    expect(plan(projection, body, rangeEdit(1, 5))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses typed text ending in a letter before bold text', () => {
    // `D*bold*` is text to Typst, with an unclosed `*` at the end.
    const { body, projection } = projectionFixture('bold-word')
    expect(plan(projection, body, rangeEdit(0, 0, [text('D')]))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses an edit that leaves a kept bold marker between two letters', () => {
    // Typst would read each `*` as text: `Word*bold*`, `a*c*`, `*bold*word`, `*b*c`, `*bold*x`.
    const refused: [string, number, number, InlineRun[]][] = [
      ['paragraph-then-bold', 4, 6, []], ['bold-runs-after-word', 1, 7, []],
      ['bold-then-paragraph', 6, 8, []], ['short-bold-then-word', 3, 4, []], ['bold-word', 6, 6, [text('x')]],
    ]
    for (const [name, from, to, content] of refused) {
      const { body, projection } = projectionFixture(name), owner = session(body)
      expect(planRangeEdit(projection, rangeEdit(from, to, content), owner.snapshot()), `${name} [${from}, ${to})`).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
      expect(owner.snapshot().document.body).toBe(body)
    }
  })

  it('refuses a range that contains a comment', () => {
    const { body, projection } = projectionFixture('comment-before-separator')
    // From the end of the visible text, and from the end of the node after the comment.
    expect(plan(projection, body, rangeEdit(6, 15))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
    expect(plan(projection, body, rangeEdit(13, 15))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a comment in the dropped suffix of the lower block', () => {
    // The quote's `]` would be written after `// c` and become part of the comment.
    const { body, projection } = projectionFixture('quote-and-paragraph-with-comment')
    expect(plan(projection, body, rangeEdit(8, 11))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a line break inside a code span', () => {
    const { body, projection } = projectionFixture('code-span-in-paragraph')
    expect(plan(projection, body, rangeEdit(4, 4, [text('p\nq')]))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a copied closer that is not a delimiter', () => {
    const { body, projection } = projectionFixture('bold-in-two-paragraphs')
    const broken = structuredClone(projection), first = broken.nodes[0] as EditableNode
    const run = first.children![1] as LiteralRun
    // The mark claims the space after its `*`, so its closer would be `* `.
    run.marks[0]!.range.to = 9
    expect(plan(broken, body, rangeEdit(5, 17, [text('Q')]))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a node with a stale structural revision', () => {
    const { body, projection } = projectionFixture('two-paragraphs')
    const stale = structuredClone(projection)
    ;(stale.nodes[2] as EditableNode).structuralRevision = 7
    expect(plan(stale, body, rangeEdit(5, 7))).toMatchObject({ kind: 'rejected', code: 'stale_revision' })
  })

  it('refuses an end inside a table cell', () => {
    const { body, projection } = projectionFixture('table-after-paragraph')
    expect(body.slice(23, 24)).toBe('b')
    expect(plan(projection, body, rangeEdit(1, 24))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a result over 4 MiB', () => {
    const length = 4 * 1024 * 1024 - 3, body = 'a'.repeat(length) + '\n\nb'
    const projection: Projection = { revision: 0, mode: 'visual', byteLength: bytes(body), diagnostics: [], nodes: [
      { kind: 'editable', range: { from: 0, to: length }, text: 'a'.repeat(length) },
      { kind: 'opaque', range: { from: length, to: length + 2 }, reason: 'unsupported_syntax' },
      { kind: 'editable', range: { from: length + 2, to: length + 3 }, text: 'b' }] }
    expect(plan(projection, body, rangeEdit(length, length + 2, [text('xyz')]))).toMatchObject({ kind: 'rejected', code: 'limit' })
  })

  it('refuses a stale projection and source mode', () => {
    const { body, projection } = projectionFixture('two-paragraphs')
    expect(plan({ ...projection, revision: 1 }, body, rangeEdit(5, 7))).toMatchObject({ kind: 'rejected', code: 'stale_revision' })
    expect(plan({ ...projection, mode: 'source' }, body, rangeEdit(5, 7))).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('keeps every local run byte-correct', () => {
    for (const entry of cases) {
      const { projection } = check(entry)
      expect(runsMatchBody(projection, entry.body), entry.name).toBe(true)
    }
  })
})
