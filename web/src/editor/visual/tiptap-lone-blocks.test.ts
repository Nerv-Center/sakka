import { afterEach, describe, expect, it } from 'vitest'
import { AllSelection, NodeSelection } from '@tiptap/pm/state'
import { destroyFixtures, fixture, key } from './tiptap-adapter-test-support'
import { parseBody } from './syntax-test-parser'

afterEach(destroyFixtures)

/** A writing view over `body` that the real parser projects, with `reparse` standing in for the syntax worker's reply. */
function open(body: string) {
  const fixed = fixture(body, parseBody(body))
  const reparse = () => { const snapshot = fixed.session.snapshot(); fixed.parse(parseBody(snapshot.document.body, snapshot.revision)) }
  return { ...fixed, reparse, body: () => fixed.session.snapshot().document.body }
}
function selectAllAndDelete(editor: ReturnType<typeof open>['editor']) {
  editor.view.dispatch(editor.state.tr.setSelection(new AllSelection(editor.state.doc))); key(editor, 'Delete')
}

describe('a body holding only Typst the writing view draws as a box', () => {
  it('stays editable after its parse arrives, and Select all and Delete removes the box', () => {
    const { editor, session, reparse, body, rejected } = open('Hello')
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: { from: 0, to: 5 }, expected: 'Hello', insert: '#custom[keep]' }],
      selection: { anchor: 0, head: 0, affinity: 'after' }, selectionAfter: { anchor: 0, head: 0, affinity: 'after' }, historyGroup: 'source' })
    reparse()
    expect(editor.isEditable).toBe(true)
    selectAllAndDelete(editor)
    expect(rejected).not.toHaveBeenCalled()
    expect(body()).toBe('')
  })
  it('deletes the box selected whole', () => {
    const { editor, body, rejected } = open('#custom[keep]')
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, 0))); key(editor, 'Delete')
    expect(rejected).not.toHaveBeenCalled()
    expect(body()).toBe('')
  })
  it.each([['a Typst box', '#custom[keep]'], ['a picture', '#import "sakka.typ": media\n\n#media("cat.png")']])('opens editable when it holds only %s', (_, start) => {
    const { editor } = open(start)
    expect(editor.isEditable).toBe(true)
  })
  it('stays editable after Quote in the empty item a cleared list leaves', () => {
    const { editor, bridge, reparse, body } = open('- ')
    expect(bridge.sourceCommand({ kind: 'snippet', id: 'quote' }, { anchor: 2, head: 2, affinity: 'after' })).toBe(true)
    reparse()
    expect(editor.isEditable).toBe(true)
    // The quote is the first block, so clearing the body keeps its style, as it keeps a list item's.
    selectAllAndDelete(editor)
    expect(body()).toBe('#quote[]')
  })
})
