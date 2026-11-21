import { describe, expect, it } from 'vitest'
import { planMarkEdit } from './mark-edit'
import { planPaste } from './paste-edit'
import { advanceLiteralProjection, planVisualEdit } from './projection'
import { planRangeEdit } from './range-edit'
import { createSourceSession } from './source-session'
import { prepareTableEdit } from './table-preview'
import { projectionFixture } from './test-projections'
import { advanceCommandProjection } from './tiptap-projection'
import type { AppliedTransaction, DocumentDraft, DocumentTransaction, EditRejected, SourceSession } from './document-types'
import type { EditableNode, MediaNode, Projection, TableNode, VisualIntent } from './types'

const bytes = (value: string) => new TextEncoder().encode(value).length
function session(body: string): SourceSession {
  const document: DocumentDraft = { body, frontmatter: { raw: '# keep', bodySeparator: '\n\n' }, tableSources: [],
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
  return createSourceSession(document)
}
function planned<T>(value: T | EditRejected): T {
  if (value && typeof value === 'object' && 'kind' in value && value.kind === 'rejected') throw new Error(`rejected: ${value.code}`)
  return value as T
}
const mediaNode = (projection: Projection) => projection.nodes.find((node): node is MediaNode => node.kind === 'editable' && node.role === 'media')
/** The local projection's media and import offsets equal the parser's for the resulting body. */
function expectOffsets(local: Projection, body: string, result: string) {
  const parsed = projectionFixture(result)
  expect(body).toBe(parsed.body)
  expect(mediaNode(local)?.media).toEqual(mediaNode(parsed.projection)!.media)
  expect(local.sakkaImport).toEqual(parsed.projection.sakkaImport)
  expect(local.mediaInsertionEnd).toEqual(parsed.projection.mediaInsertionEnd)
}
const paragraph = (projection: Projection, text: string) => projection.nodes.find((node): node is EditableNode => node.kind === 'editable' && node.text === text)!

describe('media and import offsets in local projections', () => {
  it('move after typing in a paragraph above the import', () => {
    const { body, projection } = projectionFixture('offsets-paragraph-before-import'), owner = session(body)
    const node = paragraph(projection, 'Hi')
    const intent: VisualIntent = { kind: 'replace', text: 'x', nodeRange: node.range, selection: { runRange: node.contentRange ?? node.range, anchor: 2, head: 2, affinity: 'after' } }
    const change = owner.transact(planned(planVisualEdit(projection, intent, owner.snapshot())) as DocumentTransaction) as AppliedTransaction
    expect(change.kind).toBe('applied')
    const local = advanceLiteralProjection(projection, change)
    expect(local).not.toHaveProperty('kind', 'needsParse')
    expectOffsets(local as Projection, change.document.body, 'offsets-typed-before-import')
  })
  it('move after joining two paragraphs above an image', () => {
    const { body, projection } = projectionFixture('offsets-paragraphs-before-media'), owner = session(body)
    const from = bytes('#import "sakka.typ": media\n\nFirst'), to = from + 2
    const plan = planned(planRangeEdit(projection, { from, to, content: [], selection: { anchor: from, head: to, affinity: 'after' }, historyGroup: 'range' }, owner.snapshot()))
    const change = owner.transact(plan.transaction) as AppliedTransaction
    expectOffsets(plan.projection, change.document.body, 'offsets-joined-before-media')
  })
  it('move after a paste above an image', () => {
    const { body, projection } = projectionFixture('offsets-paragraph-before-media'), owner = session(body)
    const at = bytes('#import "sakka.typ": media\n\nHello')
    const plan = planned(planPaste(projection, { from: at, to: at }, [{ kind: 'paragraph', content: [{ kind: 'text', text: 'zz' }] }], owner.snapshot(), { anchor: at, head: at, affinity: 'after' }, 'paste'))
    const change = owner.transact(plan.transaction) as AppliedTransaction
    expectOffsets(plan.projection, change.document.body, 'offsets-pasted-before-media')
  })
  it('move after bolding a paragraph above an image', () => {
    const { body, projection } = projectionFixture('offsets-paragraph-before-media'), owner = session(body)
    const from = bytes('#import "sakka.typ": media\n\n'), to = from + 5
    const plan = planned(planMarkEdit(projection, { from, to, mark: 'strong', action: 'add', selection: { anchor: from, head: to, affinity: 'after' }, historyGroup: 'mark' }, owner.snapshot()))
    const change = owner.transact(plan.transaction) as AppliedTransaction
    expectOffsets(plan.projection, change.document.body, 'offsets-bold-before-media')
  })
  it('move after turning a paragraph above an image into a heading', () => {
    const { body, projection } = projectionFixture('offsets-paragraph-before-media'), owner = session(body)
    const node = paragraph(projection, 'Hello')
    const intent: VisualIntent = { kind: 'heading', level: 1, nodeRange: node.range, selection: { runRange: node.contentRange ?? node.range, anchor: 0, head: 0, affinity: 'after' } }
    const change = owner.transact(planned(planVisualEdit(projection, intent, owner.snapshot())) as DocumentTransaction) as AppliedTransaction
    expect(change.kind).toBe('applied')
    const local = advanceCommandProjection(projection, intent, change.edits, change.revision)
    expect(local).toBeDefined()
    expectOffsets(local!, change.document.body, 'offsets-heading-before-media')
  })
  it('move after removing bold escapes a period above an image', () => {
    const { body, projection } = projectionFixture('offsets-bold-period-before-media'), owner = session(body)
    const from = bytes('#import "sakka.typ": media\n\n'), to = from + 4
    const plan = planned(planMarkEdit(projection, { from, to, mark: 'strong', action: 'remove', selection: { anchor: from, head: to, affinity: 'after' }, historyGroup: 'mark' }, owner.snapshot()))
    const change = owner.transact(plan.transaction) as AppliedTransaction
    expectOffsets(plan.projection, change.document.body, 'offsets-unbold-period-before-media')
  })
  it('move after bolding across a bracket above an image', () => {
    const { body, projection } = projectionFixture('offsets-bracket-before-media'), owner = session(body)
    const from = bytes('#import "sakka.typ": media\n\n'), to = from + 4
    const plan = planned(planMarkEdit(projection, { from, to, mark: 'strong', action: 'add', selection: { anchor: from, head: to, affinity: 'after' }, historyGroup: 'mark' }, owner.snapshot()))
    const change = owner.transact(plan.transaction) as AppliedTransaction
    expectOffsets(plan.projection, change.document.body, 'offsets-bold-bracket-before-media')
  })
  it('move after adding a table row above an image', () => {
    const { body, projection } = projectionFixture('offsets-table-before-media'), owner = session(body)
    const node = projection.nodes.find((value): value is TableNode => value.kind === 'editable' && value.role === 'table')!
    const plan = planned(prepareTableEdit(projection, { revision: projection.revision, node, row: 0, column: 0 }, { kind: 'command', command: { kind: 'row', action: 'insert', index: 1 } }, owner.snapshot()))
    const change = owner.transact(plan.transaction) as AppliedTransaction
    expectOffsets(plan.projection, change.document.body, 'offsets-row-before-media')
  })
})
