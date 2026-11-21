import { afterEach, describe, expect, it } from 'vitest'
import type { Editor } from '@tiptap/core'
import { destroyFixtures, fixture, key, select, type } from './tiptap-adapter-test-support'
import { parseBody } from './syntax-test-parser'

afterEach(destroyFixtures)

const RULE = '#line(length: 100%)'
/** A writing view over `body` that the real parser projects, with `reparse` standing in for the syntax worker's reply. */
function open(body: string) {
  const fixed = fixture(body, parseBody(body))
  const reparse = () => { const snapshot = fixed.session.snapshot(); fixed.parse(parseBody(snapshot.document.body, snapshot.revision)) }
  return { ...fixed, reparse, body: () => fixed.session.snapshot().document.body }
}
const drawn = (editor: Editor) => { const names: string[] = []; editor.state.doc.forEach(node => names.push(node.type.name)); return names }
const caret = (at: number) => ({ anchor: at, head: at, affinity: 'after' as const })

describe('Divider with the caret in a paragraph', () => {
  it('at the end of its text draws a divider, and the text typed next goes in a paragraph after it', () => {
    const { editor, bridge, reparse, body, rejected } = open('First')
    expect(bridge.sourceCommand({ kind: 'snippet', id: 'hr' }, caret(5))).toBe(true)
    reparse()
    expect(drawn(editor)).toEqual(['paragraph', 'horizontalRule', 'paragraph'])
    type(editor, 'x'); reparse()
    expect(body()).toBe(`First\n\n${RULE}\n\nx`)
    expect(drawn(editor)).toEqual(['paragraph', 'horizontalRule', 'paragraph'])
    expect(rejected).not.toHaveBeenCalled()
  })
  it('inside its text splits the paragraph around the divider', () => {
    const { editor, bridge, reparse, body } = open('First')
    expect(bridge.sourceCommand({ kind: 'snippet', id: 'hr' }, caret(2))).toBe(true)
    reparse()
    expect(body()).toBe(`Fi\n\n${RULE}\n\nrst`)
    expect(drawn(editor)).toEqual(['paragraph', 'horizontalRule', 'paragraph'])
  })
  it('in the empty paragraph Enter opened at the end of the body keeps the divider when text is typed after it', () => {
    const { editor, bridge, reparse, body } = open('First')
    select(editor, 6); key(editor, 'Enter'); reparse()
    expect(bridge.sourceCommand({ kind: 'snippet', id: 'hr' }, bridge.selection()!)).toBe(true)
    reparse()
    type(editor, 'x'); reparse()
    expect(body()).toBe(`First\n\n${RULE}\n\nx`)
    expect(drawn(editor)).toEqual(['paragraph', 'horizontalRule', 'paragraph'])
  })
})
