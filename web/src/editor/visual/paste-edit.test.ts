import { describe, expect, it } from 'vitest'
import { planPaste } from './paste-edit'
import { inlineNodes } from './projection'
import { createSourceSession } from './source-session'
import { projectionFixture, runsMatchBody } from './test-projections'
import type { InlineRun } from './clipboard'
import type { PastedBlock } from './clipboard-content'
import type { DocumentDraft, EditRejected, SourceSession } from './document-types'
import type { RangePlan } from './range-edit'
import type { Projection } from './types'

const encoder = new TextEncoder(), decoder = new TextDecoder()
const bytes = (value: string) => encoder.encode(value).length
const text = (value: string): InlineRun => ({ kind: 'text', text: value })
const runs = (content: (string | InlineRun)[]) => content.map(item => typeof item === 'string' ? text(item) : item)
const p = (...content: (string | InlineRun)[]): PastedBlock => ({ kind: 'paragraph', content: runs(content) })
const h = (level: 1 | 2 | 3, ...content: (string | InlineRun)[]): PastedBlock => ({ kind: 'heading', level, content: runs(content) })
const li = (ordered: boolean, ...content: (string | InlineRun)[]): PastedBlock => ({ kind: 'listItem', ordered, content: runs(content) })
const strong = (...content: (string | InlineRun)[]): InlineRun => ({ kind: 'strong', children: runs(content) })
const em = (...content: (string | InlineRun)[]): InlineRun => ({ kind: 'emphasis', children: runs(content) })
/** A Google Docs section: a heading, a paragraph with bold and italic text, and a two-item list. */
const section = () => [h(2, 'Trip notes'), p(strong('Day one'), ' was ', em('long')), li(false, 'Tent'), li(false, 'Stove')]

function session(body: string): SourceSession {
  const document: DocumentDraft = { body, frontmatter: { raw: '# keep', bodySeparator: '\n\n' }, tableSources: [],
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
  return createSourceSession(document)
}
function plan(name: string, from: number, to: number, blocks: PastedBlock[]): RangePlan | EditRejected {
  const { body, projection } = projectionFixture(name)
  return planPaste(projection, { from, to }, blocks, session(body).snapshot(), { anchor: from, head: to, affinity: 'after' }, 'paste')
}
/**
 * Every node with its role, ranges, runs and marks. The parser writes a blank-line separator as an
 * opaque `unsupported_syntax` node and the local projection as `paragraph_separator`; both compare as one separator.
 */
function structure(projection: Projection, body: string) {
  const raw = encoder.encode(body)
  return projection.nodes.map(node => {
    if (node.kind !== 'editable') {
      const blank = /^[ \t]*(\r\n|\r|\n)[ \t]*(\r\n|\r|\n)[ \t]*$/.test(decoder.decode(raw.subarray(node.range.from, node.range.to)))
      return node.reason === 'paragraph_separator' || node.reason === 'unsupported_syntax' && blank ? { separator: node.range } : { opaque: node.range, reason: node.reason }
    }
    return { role: node.role, range: node.range, contentRange: node.contentRange, prefixRange: node.prefixRange, level: node.level, ordered: node.ordered,
      number: node.number, capabilities: node.capabilities, text: node.text,
      children: inlineNodes(node).filter(child => child.kind !== 'text' || child.text).map(child => child.kind !== 'text' ? { kind: child.kind, range: child.range }
        : { text: child.text, range: child.range, marks: child.marks.map(mark => ({ kind: mark.kind, range: mark.range, contentRange: mark.contentRange, href: mark.href })) }) }
  })
}

type Case = { name: string; source: string; from: number; to?: number; blocks: PastedBlock[]; result: string; body: string; caret: number }
const cases: Case[] = [
  { name: 'pastes two lines as two paragraphs at the caret', source: 'two-letters', from: 1, blocks: [p('x'), p('y')], result: 'pasted-two-paragraphs', body: 'Ax\n\nyB', caret: 5 },
  { name: 'pastes paragraphs into a list item as list items', source: 'list-item-ab', from: 3, blocks: [p('x'), p('y')], result: 'pasted-list-items', body: '- Ax\n- yB', caret: 8 },
  { name: 'pastes a heading and a list between paragraphs', source: 'two-letters', from: 1, blocks: [p('x'), h(2, 'Head'), li(false, 'one'), li(false, 'two'), p('y')],
    result: 'pasted-heading-and-list', body: 'Ax\n\n== Head\n\n- one\n- two\n\nyB', caret: 27 },
  { name: 'replaces a selection across paragraphs with pasted paragraphs', source: 'two-paragraphs', from: 2, to: 10, blocks: [p('x'), p('y')],
    result: 'pasted-over-two-paragraphs', body: 'Fix\n\nyond', caret: 6 },
  { name: 'keeps Typst-looking pasted text as text', source: 'two-letters', from: 1, blocks: [p('#set text(red) *x* $y$'), p('// note'), p('= Title')],
    result: 'pasted-typst-looking-text', body: 'A\\#set text(red) \\*x\\* \\$y\\$\n\n\\// note\n\n\\= TitleB', caret: 48 },
  { name: 'drops bold nested in bold when pasting into a bold run', source: 'bold-in-paragraph', from: 5, blocks: [p(strong('x')), p(strong('y'))],
    result: 'pasted-into-bold', body: 'ab *cx*\n\n*yd* ef', caret: 11 },
  { name: 'keeps CRLF line endings between pasted paragraphs', source: 'crlf-paragraphs', from: 1, blocks: [p('x'), p('y')], result: 'pasted-with-crlf', body: 'Ax\r\n\r\ny\r\n\r\nB', caret: 7 },
  { name: 'keeps CRLF line endings between pasted list items', source: 'crlf-list-items', from: 3, blocks: [p('x'), p('y')], result: 'pasted-crlf-list-items', body: '- Ax\r\n- y\r\n- B', caret: 9 },
  { name: 'pastes into an ordered list item as ordered items', source: 'enum-item-ab', from: 4, blocks: [p('x'), li(false, 'u'), p('y')],
    result: 'pasted-into-enum-item', body: '1. Ax\n- u\n+ yB', caret: 13 },
  { name: 'pastes one heading inline without changing the block', source: 'two-letters', from: 1, blocks: [h(1, 'T')], result: 'pasted-heading-inline', body: 'ATB', caret: 2 },
  // The line ending after the item is a whitespace node of its own; the end must stay with the item.
  { name: 'pastes one line at the end of a list item', source: 'two-list-items', from: 3, blocks: [p('x')], result: 'pasted-at-list-item-end', body: '- ax\n- b', caret: 4 },
  // Typst reads `*` between two letters as text, so the mark goes and the text stays.
  { name: 'drops bold that would sit inside a word', source: 'two-letters', from: 1, blocks: [p(strong('x'))], result: 'pasted-bold-in-word', body: 'AxB', caret: 2 },
  { name: 'drops bold whose opener follows a letter', source: 'one-letter', from: 1, blocks: [p(strong('x'))], result: 'pasted-bold-after-letter', body: 'Ax', caret: 2 },
  { name: 'keeps bold between spaces', source: 'plain-words', from: 2, blocks: [p(strong('x'), ' ')], result: 'pasted-bold-between-spaces', body: 'a *x* b', caret: 6 },
  { name: 'pastes one paragraph into a quote', source: 'quote-and-paragraph', from: 8, blocks: [p('x')], result: 'pasted-into-quote', body: '#quote[ax]\n\nb', caret: 9 },
  { name: 'pastes one line into a code run as plain text', source: 'code-span-in-paragraph', from: 4, blocks: [p(strong('q'))], result: 'pasted-into-code', body: 'a `xqy` b', caret: 5 },
  { name: 'turns a vertical tab into a line break', source: 'two-letters', from: 1, blocks: [p('c\u000bd'), p('e')], result: 'pasted-vertical-tab', body: 'Ac#linebreak()d\n\neB', caret: 18 },
  { name: 'drops control characters', source: 'two-letters', from: 1, blocks: [p('c\u0001d'), p('e\u0007')], result: 'pasted-without-controls', body: 'Acd\n\neB', caret: 6 },
  { name: 'keeps a quote in a link target', source: 'two-letters', from: 1, blocks: [p({ kind: 'link', href: 'https://x/?q="a"', children: [text('l')] })],
    result: 'pasted-link-with-quote', body: 'A#link("https://x/?q=\\"a\\"")[l]B', caret: 31 },
  // A heading or list item ends at its line ending, which stays outside as a whitespace node.
  { name: 'pastes a list item into a paragraph before a list', source: 'intro-then-list', from: 3, blocks: [p('x'), li(false, 'y')],
    result: 'pasted-list-item-before-list', body: 'Somx\n\n- ye intro:\n- a', caret: 9 },
  { name: 'pastes a heading into a paragraph before a list', source: 'intro-then-list', from: 3, blocks: [p('x'), h(2, 'y')],
    result: 'pasted-heading-before-list', body: 'Somx\n\n== ye intro:\n- a', caret: 10 },
  { name: 'pastes a list item into a paragraph before a list with CRLF', source: 'crlf-intro-then-list', from: 2, blocks: [p('x'), li(false, 'y')],
    result: 'pasted-crlf-list-item-before-list', body: 'Inx\r\n\r\n- ytro\r\n- a', caret: 10 },
  { name: 'pastes a heading into a paragraph before a list with CRLF', source: 'crlf-intro-then-list', from: 2, blocks: [p('x'), h(2, 'y')],
    result: 'pasted-crlf-heading-before-list', body: 'Inx\r\n\r\n== ytro\r\n- a', caret: 11 },
  // A paragraph covers the line ending before a heading or list item.
  { name: 'pastes paragraphs into a heading before a list item', source: 'heading-then-list-item', from: 3, blocks: [p('x'), p('y')],
    result: 'pasted-paragraph-after-heading', body: '= Ax\n\nyB\n- C', caret: 7 },
  { name: 'pastes paragraphs over a list item before another', source: 'paragraph-then-two-items', from: 1, to: 7, blocks: [p('x'), p('y')],
    result: 'pasted-paragraph-after-list-item', body: 'Px\n\nyB\n- C', caret: 5 },
  { name: 'pastes paragraphs into a heading at the end of the body', source: 'heading-at-body-end', from: 3, blocks: [p('x'), p('y')],
    result: 'pasted-paragraph-at-body-end', body: '= Ax\n\nyB\n', caret: 7 },
  // A heading ends at the first line ending; the rest of the paragraph stays a paragraph.
  { name: 'pastes a heading into a wrapped paragraph', source: 'wrapped-paragraph', from: 2, blocks: [p('x'), h(2, 'y')],
    result: 'pasted-heading-into-wrapped-paragraph', body: 'Sox\n\n== yme intro\nmore text', caret: 9 },
  // An indented line continues a list item.
  { name: 'pastes a list item into a paragraph with an indented line', source: 'indented-continuation', from: 2, blocks: [p('x'), li(false, 'y')],
    result: 'pasted-list-item-into-indented-paragraph', body: 'Sox\n\n- yme intro\n  more text', caret: 8 },
  // Nothing of an empty line comes before the paste, so the first pasted block keeps its kind.
  { name: 'pastes a section on an empty line with its heading', source: 'paragraph-then-empty-line', from: 7, blocks: section(),
    result: 'pasted-section-on-empty-line', body: 'Start\n\n== Trip notes\n\n*Day one* was _long_\n\n- Tent\n- Stove', caret: 58 },
  { name: 'pastes a section into an empty body with its heading', source: 'media-insert-empty', from: 0, blocks: section(),
    result: 'pasted-section-into-empty-body', body: '== Trip notes\n\n*Day one* was _long_\n\n- Tent\n- Stove', caret: 51 },
  { name: 'pastes a list on an empty line as a list', source: 'paragraph-then-empty-line', from: 7, blocks: [li(false, 'Tent'), li(false, 'Stove')],
    result: 'pasted-list-on-empty-line', body: 'Start\n\n- Tent\n- Stove', caret: 21 },
  { name: 'pastes one heading on an empty line as a heading', source: 'paragraph-then-empty-line', from: 7, blocks: [h(2, 'Trip notes')],
    result: 'pasted-heading-on-empty-line', body: 'Start\n\n== Trip notes', caret: 20 },
  { name: 'pastes one heading over a whole paragraph as a heading', source: 'three-paragraphs', from: 5, to: 8, blocks: [h(2, 'X')],
    result: 'pasted-heading-over-paragraph', body: 'One\n\n== X\n\nThree', caret: 9 },
  // Text before the caret is joined by the first block, which takes that paragraph's role.
  { name: 'joins a pasted heading to the text before the caret', source: 'one-word', from: 5, blocks: section(),
    result: 'pasted-section-after-word', body: 'StartTrip notes\n\n*Day one* was _long_\n\n- Tent\n- Stove', caret: 53 },
  { name: 'keeps a pasted heading at the start of a line before its text', source: 'three-letters', from: 0, blocks: [h(2, 'Trip notes'), p('Day')],
    result: 'pasted-section-before-word', body: '== Trip notes\n\nDayXYZ', caret: 18 },
  { name: 'pastes one heading inline before the text of a line', source: 'three-letters', from: 0, blocks: [h(2, 'Trip notes')],
    result: 'pasted-heading-before-word', body: 'Trip notesXYZ', caret: 10 },
  // A space before a kept `*` leaves it an opener.
  { name: 'pastes paragraphs before bold text after a space', source: 'bold-word', from: 0, blocks: [p('x'), p('D ')],
    result: 'pasted-before-bold-after-space', body: 'x\n\nD *bold*', caret: 5 },
  // A `*` before a bracket or a quote opens bold even after a letter.
  { name: 'pastes paragraphs before bold text that starts with a bracket', source: 'bold-bracket', from: 0, blocks: [p('x'), p('D')],
    result: 'pasted-before-bold-bracket', body: 'x\n\nD*(x)*', caret: 4 },
  { name: 'pastes paragraphs before bold text that starts with a quote', source: 'bold-quote', from: 0, blocks: [p('x'), p('D')],
    result: 'pasted-before-bold-quote', body: 'x\n\nD*"x"*', caret: 4 },
  { name: 'pastes one line before bold text after a space', source: 'bold-word', from: 0, blocks: [p('D ')],
    result: 'typed-before-bold-after-space', body: 'D *bold*', caret: 2 },
  { name: 'pastes one line before bold text that starts with a bracket', source: 'bold-bracket', from: 0, blocks: [p('D')],
    result: 'typed-before-bold-bracket', body: 'D*(x)*', caret: 1 },
  // An indented line after a new list item would continue it, so the list item goes in inline; a heading ends at its line.
  { name: 'pastes one list item inline over a line before an indented list', source: 'line-then-indented-list', from: 0, to: 1, blocks: [li(false, 'y')],
    result: 'pasted-list-item-inline-before-indented-list', body: 'y\n  - b', caret: 1 },
  { name: 'pastes one heading over a line before an indented list', source: 'line-then-indented-list', from: 0, to: 1, blocks: [h(2, 'T')],
    result: 'pasted-heading-over-line-before-indented-list', body: '== T\n  - b', caret: 4 },
  // Blank lines between them do not end the list item, so the indented line would still continue it.
  { name: 'pastes one list item inline over a line before a blank line and an indented line', source: 'line-then-blank-indented-line', from: 0, to: 5, blocks: [li(false, 'y')],
    result: 'pasted-list-item-inline-before-blank-indented-line', body: 'y\n\n  C', caret: 1 },
  // The paragraph holds its trailing line ending as a space; the line ending stays after the new block.
  { name: 'pastes one heading over the visible text of the last line', source: 'paragraph-then-line', from: 3, to: 4, blocks: [h(2, 'T')],
    result: 'pasted-heading-over-last-line', body: 'A\n\n== T\n', caret: 7 },
  { name: 'pastes one heading over a line before a heading', source: 'line-then-heading', from: 0, to: 1, blocks: [h(2, 'T')],
    result: 'pasted-heading-over-line-before-heading', body: '== T\n= H', caret: 4 },
  { name: 'pastes one list item over a line before a list', source: 'list-paragraph-list', from: 5, to: 6, blocks: [li(false, 'y')],
    result: 'pasted-list-item-over-line-before-list', body: '- a\n\n- y\n- b', caret: 8 },
  { name: 'pastes one heading over a line and its trailing line ending', source: 'paragraph-then-line', from: 3, to: 5, blocks: [h(2, 'T')],
    result: 'pasted-heading-over-line-and-break', body: 'A\n\n== T', caret: 7 },
]
function check(entry: Case): RangePlan {
  const { body, projection } = projectionFixture(entry.source), owner = session(body), to = entry.to ?? entry.from
  const result = planPaste(projection, { from: entry.from, to }, entry.blocks, owner.snapshot(), { anchor: entry.from, head: to, affinity: 'after' }, 'paste')
  if ('kind' in result) throw new Error(`${entry.name}: rejected ${result.code}`)
  const applied = owner.transact(result.transaction)
  if (applied.kind !== 'applied') throw new Error(`${entry.name}: transaction rejected ${applied.code}`)
  expect(applied.document.body).toBe(entry.body)
  const parsed = projectionFixture(entry.result)
  expect(parsed.body).toBe(entry.body)
  expect(structure(result.projection, entry.body)).toEqual(structure(parsed.projection, entry.body))
  expect(result.projection.byteLength).toBe(bytes(entry.body))
  expect(result.projection.revision).toBe(projection.revision + 1)
  expect(runsMatchBody(result.projection, entry.body)).toBe(true)
  expect(result.transaction).toMatchObject({ baseRevision: 0, origin: 'visual', historyGroup: 'paste', selectionAfter: { anchor: entry.caret, head: entry.caret } })
  // Every block the paste wrote, from the one holding the start to the one holding the caret, waits for the parse.
  const written = result.projection.nodes.filter(node => node.kind === 'editable' && node.range.to >= entry.from && node.range.from < entry.caret)
  expect(written.length).toBeGreaterThan(0)
  for (const node of written) expect(node).toMatchObject({ structuralRevision: projection.revision })
  return result
}

describe('paste into the writing view', () => {
  for (const entry of cases) it(entry.name, () => { check(entry) })

  it('reads an indented line after a blank line as part of the list item before it', () => {
    expect(projectionFixture('list-item-then-blank-indented-line').projection.nodes.map(node => node.kind)).toEqual(['opaque'])
  })

  it('keeps Typst-looking pasted text as text in the raw source', () => {
    const raw = check(cases.find(entry => entry.result === 'pasted-typst-looking-text')!).transaction.edits.map(edit => edit.insert).join('')
    expect(raw).toContain('\\#set text(red) \\*x\\* \\$y\\$')
    expect(raw).toContain('\\// note')
    expect(raw).toContain('\\= Title')
  })

  it('writes the paste as one edit over the changed bytes', () => {
    const result = check(cases[3]!)
    expect(result.transaction.edits).toEqual([{ range: { from: 2, to: 10 }, expected: 'rst\n\nSec', insert: 'x\n\ny' }])
  })

  it('refuses several paragraphs inside a quote', () => {
    expect(plan('quote-and-paragraph', 8, 8, [p('x'), p('y')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('pastes one line into a code run and refuses a backtick', () => {
    check(cases.find(entry => entry.result === 'pasted-into-code')!)
    expect(plan('code-span-in-paragraph', 4, 4, [p('q`')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
    expect(plan('code-span-in-paragraph', 4, 4, [p('q', { kind: 'break' }, 'r')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
    expect(plan('code-span-in-paragraph', 4, 4, [p('q'), p('r')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a paste over 4 MiB', () => {
    // Each block stays under the clipboard's 1 MiB limit; together they cross the body limit.
    const blocks = Array.from({ length: 5 }, () => p('x'.repeat(900_000)))
    expect(plan('two-letters', 1, 1, blocks)).toMatchObject({ kind: 'rejected', code: 'limit' })
    expect(plan('two-letters', 1, 1, [p('x'.repeat(4 * 1024 * 1024))])).toMatchObject({ kind: 'rejected', code: 'limit' })
  })

  it('refuses pasted text with a lone surrogate', () => {
    const lone = 'a' + String.fromCharCode(0xd800) + 'b'
    expect(plan('two-letters', 1, 1, [p(lone)])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
    expect(plan('two-letters', 1, 1, [p('x'), p(lone)])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
    expect(plan('two-letters', 1, 1, [p({ kind: 'link', href: 'https://x/' + lone, children: [text('l')] })])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses several blocks from a block that holds no text', () => {
    // The selection starts in a Typst block and ends in the list item.
    expect(plan('typst-block-and-list-item', 0, 15, [p('x'), p('y')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses pasting paragraphs into a heading followed by a line of text', () => {
    // Typst would join the line after the heading into the pasted paragraph.
    expect(plan('heading-then-line', 3, 3, [p('x'), p('y')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses pasting paragraphs into a heading followed by a block on the next line', () => {
    expect(plan('heading-then-term', 3, 3, [p('x'), p('y')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses pasting a list item into a paragraph before an indented list', () => {
    // The indented list would nest under the new list item.
    expect(plan('intro-then-indented-list', 3, 3, [p('x'), li(false, 'y')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a list item before an indented line after a heading', () => {
    // The indented line would continue the new list item.
    expect(plan('heading-then-indented-line', 3, 3, [p('x'), li(false, 'y')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a cut inside bold that runs onto the next line', () => {
    // The bold run keeps the new list item going past the line ending.
    expect(plan('bold-across-lines', 2, 2, [p('x'), li(false, 'y')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a cut inside a link that runs onto the next line', () => {
    expect(plan('link-across-lines', 2, 2, [p('x'), li(false, 'y')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses pasted text ending in a letter before kept bold text', () => {
    // `*` between two word characters is text to Typst, so the bold run would be left unclosed.
    for (const [name, at, blocks] of [['bold-word', 0, [p('x'), p('D')]], ['word-then-bold', 2, [p('x'), p('D')]], ['bold-word', 0, [h(2, 'T'), p('D')]]] as const) {
      expect(plan(name, at, at, [...blocks]), `${name} at ${at}`).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
    }
  })

  it('refuses one line ending in a letter before kept bold text', () => {
    expect(plan('bold-word', 0, 0, [p('D')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses pasted text starting with a letter after kept bold text', () => {
    // `*bold*x` reads the closing `*` as text.
    expect(plan('bold-word', 6, 6, [p('x')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
    expect(plan('bold-word', 6, 6, [p('x'), p('D')])).toMatchObject({ kind: 'rejected', code: 'unsupported_edit' })
  })

  it('refuses a stale projection', () => {
    const { body, projection } = projectionFixture('two-letters')
    const result = planPaste({ ...projection, revision: 3 }, { from: 1, to: 1 }, [p('x'), p('y')], session(body).snapshot(), { anchor: 1, head: 1, affinity: 'after' }, 'paste')
    expect(result).toMatchObject({ kind: 'rejected', code: 'stale_revision' })
  })
})
