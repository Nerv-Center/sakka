import { describe, expect, it } from 'vitest'
import { planMediaInsert, type InsertPoint, type MediaInsert } from './media-insert'
import { advanceLiteralProjection, planVisualEdit } from './projection'
import { createSourceSession } from './source-session'
import { projectionFixture } from './test-projections'
import type { AppliedTransaction, DocumentDraft, DocumentTransaction, EditRejected, RawSelection, SourceSession } from './document-types'
import type { EditableNode, Projection, VisualIntent } from './types'

const IMPORT = '#import "sakka.typ": media\n\n'
const CAT: MediaInsert = { call: 'media', name: 'cat.png' }
const VIDEO: MediaInsert = { call: 'youtube', videoId: 'dQw4w9WgXcQ' }
const LONG_LINK = '#youtube("https://www.youtube.com/watch?v=dQw4w9WgXcQ")'
const bytes = (value: string) => new TextEncoder().encode(value).length
function session(body: string): SourceSession {
  const document: DocumentDraft = { body, frontmatter: { raw: '# keep', bodySeparator: '\n\n' }, tableSources: [],
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
  return createSourceSession(document)
}
const caret = (at: number): InsertPoint => ({ kind: 'caret', selection: { anchor: at, head: at, affinity: 'after' } })
const range = (anchor: number, head: number): InsertPoint => ({ kind: 'caret', selection: { anchor, head, affinity: 'after' } })
const before = (block: number): InsertPoint => ({ kind: 'before', block })
const rejected = (value: DocumentTransaction | EditRejected) => 'kind' in value ? value.code : 'planned'

/** Plans the insert on the named fixture, applies it, and returns the plan and the resulting body. */
function insert(name: string, value: MediaInsert, point: InsertPoint | ((projection: Projection) => InsertPoint)) {
  const { body, projection } = projectionFixture(name), owner = session(body)
  const planned = planMediaInsert(projection, value, typeof point === 'function' ? point(projection) : point, owner.snapshot())
  if ('kind' in planned) throw new Error(`rejected: ${planned.code}`)
  const applied = owner.transact(planned)
  expect(applied.kind).toBe('applied')
  const result = (applied as AppliedTransaction).document.body
  return { planned, body: result, after: (applied as AppliedTransaction).selectionAfter }
}
function refused(name: string, value: MediaInsert, point: InsertPoint, change?: (projection: Projection) => void) {
  const { body, projection } = projectionFixture(name), owner = session(body)
  const shown = structuredClone(projection)
  change?.(shown)
  return rejected(planMediaInsert(shown, value, point, owner.snapshot()))
}
/** A caret just after the first `)` that closes `call` in `body`. */
const afterCall = (body: string, call: string): RawSelection => {
  const at = bytes(body.slice(0, body.indexOf(call) + call.length))
  return { anchor: at, head: at, affinity: 'after' }
}

/**
 * `body` is the named fixture's body, and in its parsed projection the label sits in the gap right
 * after the `role` block, ahead of the media block.
 */
function expectLabelOn(name: string, body: string, label: string, role: 'heading' | 'paragraph') {
  const parsed = projectionFixture(name)
  expect(body).toBe(parsed.body)
  const nodes = parsed.projection.nodes, media = nodes.findIndex(node => node.kind === 'editable' && node.role === 'media')
  const gap = nodes[media - 1]!, owner = nodes[media - 2]!
  expect(gap.kind).toBe('opaque')
  expect(new TextDecoder().decode(new TextEncoder().encode(body).subarray(gap.range.from, gap.range.to)).trim()).toBe(label)
  expect(owner.kind === 'editable' ? owner.role ?? 'paragraph' : owner.kind).toBe(role)
}

describe('planMediaInsert', () => {
  it('splits a plain paragraph at the caret', () => {
    const { planned, body, after } = insert('media-insert-paragraph', CAT, caret(1))
    expect(body).toBe(IMPORT + 'A\n\n#media("cat.png")\n\nB')
    expect(planned.edits).toEqual([
      { range: { from: 0, to: 0 }, expected: '', insert: IMPORT },
      { range: { from: 1, to: 1 }, expected: '', insert: '\n\n#media("cat.png")\n\n' },
    ])
    expect(planned).toMatchObject({ origin: 'toolbar', historyGroup: 'media:insert:0', selection: { anchor: 1, head: 1, affinity: 'after' } })
    expect(planned.selectionAfter).toEqual(afterCall(body, '#media("cat.png")'))
    expect(after).toEqual(planned.selectionAfter)
  })
  it('inserts after a paragraph when the caret is at its end, before it when at its start', () => {
    expect(insert('media-insert-paragraph', CAT, caret(2)).body).toBe(IMPORT + 'AB\n\n#media("cat.png")\n\n')
    const start = insert('media-insert-paragraph', CAT, caret(0))
    expect(start.body).toBe(IMPORT + '#media("cat.png")\n\nAB')
    expect(start.planned.edits).toEqual([{ range: { from: 0, to: 0 }, expected: '', insert: IMPORT + '#media("cat.png")\n\n' }])
    expect(start.planned.selectionAfter).toEqual(afterCall(start.body, '#media("cat.png")'))
  })
  it('writes the alt text and caption it was given as escaped strings, and leaves empty ones out', () => {
    const described: MediaInsert = { call: 'media', name: 'cat.png', alt: 'Say "hi" \\ ok', caption: 'Mochi, 2025' }
    expect(insert('media-insert-paragraph', described, caret(2)).body)
      .toBe(IMPORT + 'AB\n\n#media("cat.png", alt: "Say \\"hi\\" \\\\ ok", caption: "Mochi, 2025")\n\n')
    expect(insert('media-insert-paragraph', { call: 'media', name: 'cat.png', alt: '', caption: 'Only' }, caret(2)).body)
      .toBe(IMPORT + 'AB\n\n#media("cat.png", caption: "Only")\n\n')
    expect(insert('media-insert-paragraph', { call: 'media', name: 'cat.png', alt: 'Only', caption: '' }, caret(2)).body)
      .toBe(IMPORT + 'AB\n\n#media("cat.png", alt: "Only")\n\n')
  })
  it('inserts after a paragraph holding a selection', () => {
    const { planned, body } = insert('media-insert-paragraph', CAT, range(0, 1))
    expect(body).toBe(IMPORT + 'AB\n\n#media("cat.png")\n\n')
    expect(planned.selection).toEqual({ anchor: 0, head: 1, affinity: 'after' })
  })
  it('extends an existing sakka import', () => {
    const { planned, body } = insert('media-insert-youtube-import', CAT, caret(bytes('#import "sakka.typ": youtube\n\nText')))
    expect(body).toBe('#import "sakka.typ": youtube, media\n\nText\n\n#media("cat.png")\n\n')
    expect(planned.edits[0]).toEqual({ range: { from: 28, to: 28 }, expected: '', insert: ', media' })
    expect(planned.selectionAfter).toEqual(afterCall(body, '#media("cat.png")'))
  })
  it('adds no import under a wildcard or when the import binds the call', () => {
    const wildcard = insert('media-insert-wildcard', CAT, caret(bytes('#import "sakka.typ": *\n\nText')))
    expect(wildcard.body).toBe('#import "sakka.typ": *\n\nText\n\n#media("cat.png")\n\n')
    expect(wildcard.planned.edits).toHaveLength(1)
    const bound = insert('media-insert-youtube-import', VIDEO, caret(bytes('#import "sakka.typ": youtube\n\nText')))
    expect(bound.body).toBe('#import "sakka.typ": youtube\n\nText\n\n' + LONG_LINK + '\n\n')
    expect(bound.planned.edits).toHaveLength(1)
  })
  it('moves the sakka import to the top when it comes after the insertion point', () => {
    const { body } = insert('media-insert-import-after', CAT, caret(4))
    expect(body).toBe(IMPORT + 'Text\n\n#media("cat.png")\n\n#media("a.jpg")')
  })
  it('inserts after a heading holding the caret', () => {
    const { body, planned } = insert('media-insert-heading', CAT, caret(3))
    expect(body).toBe(IMPORT + '= Title\n\n#media("cat.png")\n\nBody')
    expect(planned.selectionAfter).toEqual(afterCall(body, '#media("cat.png")'))
  })
  it('inserts before a given block', () => {
    const { body, planned } = insert('two-paragraphs', CAT, before(2))
    expect(body).toBe(IMPORT + 'First\n\n#media("cat.png")\n\nSecond')
    expect(planned.selection).toEqual({ anchor: 7, head: 7, affinity: 'after' })
    expect(planned.selectionAfter).toEqual(afterCall(body, '#media("cat.png")'))
    expect(insert('two-paragraphs', CAT, before(0)).body).toBe(IMPORT + '#media("cat.png")\n\nFirst\n\nSecond')
  })
  it('appends at the end for the block after the last', () => {
    const { body } = insert('two-paragraphs', CAT, projection => before(projection.nodes.length))
    expect(body).toBe(IMPORT + 'First\n\nSecond\n\n#media("cat.png")\n\n')
  })
  it('refuses a paragraph separator or a block out of range as the drop point', () => {
    const separator = (projection: Projection) => { const node = projection.nodes[1]!; if (node.kind === 'opaque') node.reason = 'paragraph_separator' }
    expect(refused('two-paragraphs', CAT, before(1), separator)).toBe('unsupported_edit')
    for (const block of [-1, 4, 1.5, Number.NaN]) expect(refused('two-paragraphs', CAT, before(block))).toBe('unsupported_edit')
  })
  it('inserts into an empty body', () => {
    const { body, planned } = insert('media-insert-empty', CAT, caret(0))
    expect(body).toBe(IMPORT + '#media("cat.png")\n\n')
    expect(planned.edits).toHaveLength(1)
  })
  it('refuses after a binding that shadows media', () => {
    const body = '#import "sakka.typ": media\n\nText\n\n#let media = 1\n\nAfter'
    expect(refused('media-insert-shadowed', CAT, caret(bytes(body) - 2))).toBe('unsupported_edit')
    expect(refused('media-insert-shadowed', CAT, before(4))).toBe('unsupported_edit')
    expect(insert('media-insert-shadowed', CAT, caret(30)).body).toBe('#import "sakka.typ": media\n\nTe\n\n#media("cat.png")\n\nxt\n\n#let media = 1\n\nAfter')
  })
  it('refuses after a renamed media module', () => {
    expect(refused('media-insert-renamed-module', CAT, caret(39))).toBe('unsupported_edit')
  })
  it('refuses stale input', () => {
    expect(refused('media-insert-paragraph', CAT, caret(1), projection => { projection.revision = 1 })).toBe('stale_revision')
    expect(refused('media-insert-paragraph', CAT, caret(1), projection => { projection.mode = 'source' })).toBe('stale_revision')
  })
  it('refuses a split that would start a list item', () => {
    expect(refused('media-insert-list-marker', CAT, caret(2))).toBe('unsupported_edit')
  })
  it('returns the refusal of the paragraph split proof', () => {
    const { body, projection } = projectionFixture('media-insert-split-comment'), owner = session(body)
    const node = projection.nodes[0] as EditableNode
    const proof = planVisualEdit(projection, { kind: 'paragraph', nodeRange: node.range, selection: { runRange: node.children![0]!.range, anchor: 2, head: 2, affinity: 'after' } }, owner.snapshot())
    expect(rejected(proof)).toBe('unsupported_edit')
    expect(refused('media-insert-split-comment', CAT, caret(2))).toBe('unsupported_edit')
  })
  it('keeps a label after a heading on the heading', () => {
    for (const point of [caret(3), before(1)]) {
      const { body } = insert('media-insert-heading-label', CAT, point)
      expect(body).toBe(IMPORT + '= Title <intro>\n\n#media("cat.png")\n\nSee @intro.')
      expectLabelOn('media-inserted-heading-label', body, '<intro>', 'heading')
    }
  })
  it('keeps a label on the next line on the heading', () => {
    const { body } = insert('media-insert-heading-label-line', CAT, caret(3))
    expect(body).toBe(IMPORT + '= Title\n<intro>\n\n#media("cat.png")\n\nBody')
    expectLabelOn('media-inserted-heading-label-line', body, '<intro>', 'heading')
  })
  it('keeps a label after a paragraph break on the paragraph', () => {
    for (const point of [caret(4), before(1)]) {
      const { body } = insert('media-insert-paragraph-label', CAT, point)
      expect(body).toBe(IMPORT + 'Text\n\n<l>\n\n#media("cat.png")\n\nBody')
      expectLabelOn('media-inserted-paragraph-label', body, '<l>', 'paragraph')
    }
  })
  it('refuses a label followed by more text on its line', () => {
    expect(refused('media-insert-heading-label-text', CAT, caret(3))).toBe('unsupported_edit')
  })
  it('merges the import item and the call at the end of an import-only body', () => {
    for (const point of [caret(bytes('#import "sakka.typ": youtube')), before(1)]) {
      const { body, planned } = insert('media-insert-import-only', CAT, point)
      expect(planned.edits).toEqual([{ range: { from: 28, to: 28 }, expected: '', insert: ', media\n\n#media("cat.png")\n\n' }])
      expect(body).toBe('#import "sakka.typ": youtube, media\n\n#media("cat.png")\n\n')
      expect(planned.selectionAfter).toEqual(afterCall(body, '#media("cat.png")'))
    }
  })
  it('accepts an insertion at the start of a binding that shadows media', () => {
    const { body, projection } = projectionFixture('media-insert-binding-paragraph')
    expect(projection.mediaInsertionEnd).toBe(projection.nodes[3]!.range.from)
    expect(insert('media-insert-binding-paragraph', CAT, before(3)).body).toBe(body.replace('#let', '#media("cat.png")\n\n#let'))
    expect(insert('media-insert-shadowed', CAT, before(2)).body).toBe('#import "sakka.typ": media\n\nText\n\n#media("cat.png")\n\n#let media = 1\n\nAfter')
  })
  it('keeps the indentation of the block a drop point names', () => {
    const { body } = insert('media-insert-indented', CAT, before(2))
    expect(body).toBe(IMPORT + 'First\n\n#media("cat.png")\n\n  Second')
  })
  it('refuses a caret with no block', () => {
    expect(refused('media-insert-paragraph', CAT, caret(3))).toBe('unsupported_edit')
  })
  it('escapes a quote in a file name', () => {
    expect(insert('media-insert-paragraph', { call: 'media', name: 'a"b.png' }, caret(2)).body).toBe(IMPORT + 'AB\n\n#media("a\\"b.png")\n\n')
  })
  it('refuses an empty file name or a bad video id', () => {
    expect(refused('media-insert-paragraph', { call: 'media', name: '' }, caret(2))).toBe('unsupported_edit')
    for (const videoId of ['dQw4w9WgXc', 'dQw4w9WgXcQQ', 'dQw4w9WgXc"', 'https://youtu.be/dQw4w9WgXcQ'])
      expect(refused('media-insert-paragraph', { call: 'youtube', videoId }, caret(2))).toBe('unsupported_edit')
  })
  it('writes the youtube import item and the long link', () => {
    const { body, planned } = insert('media-insert-paragraph', VIDEO, caret(2))
    expect(body).toBe('#import "sakka.typ": youtube\n\nAB\n\n' + LONG_LINK + '\n\n')
    expect(planned.selectionAfter).toEqual(afterCall(body, LONG_LINK))
  })
  it('keeps CRLF line endings', () => {
    const { body } = insert('media-insert-crlf', CAT, caret(5))
    expect(body).toBe('#import "sakka.typ": media\r\n\r\nFirst\r\n\r\n#media("cat.png")\r\n\r\nSecond')
  })
  it('extends the import at its moved offset after typing above it', () => {
    const { body, projection } = projectionFixture('offsets-paragraph-before-import'), owner = session(body)
    const node = projection.nodes.find((item): item is EditableNode => item.kind === 'editable' && item.text === 'Hi')!
    const intent: VisualIntent = { kind: 'replace', text: 'x', nodeRange: node.range, selection: { runRange: node.contentRange ?? node.range, anchor: 2, head: 2, affinity: 'after' } }
    const typed = owner.transact(planVisualEdit(projection, intent, owner.snapshot()) as DocumentTransaction) as AppliedTransaction
    expect(typed.kind).toBe('applied')
    const local = advanceLiteralProjection(projection, typed) as Projection
    expect(local).not.toHaveProperty('kind', 'needsParse')
    const block = local.nodes.findIndex(item => item.kind === 'editable' && item.role === 'media')
    const planned = planMediaInsert(local, VIDEO, before(block), owner.snapshot()) as DocumentTransaction
    expect(rejected(planned)).toBe('planned')
    expect(planned.edits[0]).toEqual({ range: { from: 31, to: 31 }, expected: '', insert: ', youtube' })
    const applied = owner.transact(planned) as AppliedTransaction
    expect(applied.document.body).toBe('Hix\n\n#import "sakka.typ": media, youtube\n\n' + LONG_LINK + '\n\n#media("a.jpg", alt: "x")\n\n#let media = 1')
  })
})
