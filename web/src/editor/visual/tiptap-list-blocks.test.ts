import { afterEach, describe, expect, it } from 'vitest'
import type { Editor } from '@tiptap/core'
import { destroyFixtures, fixture, type } from './tiptap-adapter-test-support'
import { parseBody } from './syntax-test-parser'

afterEach(destroyFixtures)

function open(body: string) {
  const fixed = fixture(body, parseBody(body))
  const reparse = () => { const snapshot = fixed.session.snapshot(); fixed.parse(parseBody(snapshot.document.body, snapshot.revision)) }
  return { ...fixed, reparse, body: () => fixed.session.snapshot().document.body }
}
const drawn = (editor: Editor) => { const names: string[] = []; editor.state.doc.forEach(node => names.push(node.type.name)); return names }
const caret = (at: number) => ({ anchor: at, head: at, affinity: 'after' as const })

describe('Divider and Quote with the caret in a list item', () => {
  it.each([
    // An empty paragraph follows the divider to hold the caret; the caret goes inside the quote.
    ['Divider', 'hr', ['horizontalRule', 'paragraph'], '#line(length: 100%)\n\n'],
    ['Quote', 'quote', ['blockquote'], '#quote[]'],
  ])('%s in the empty item a cleared list leaves draws that block, not Typst', (_, id, nodes, source) => {
    const { editor, bridge, reparse, body, rejected } = open('- ')
    expect(bridge.sourceCommand({ kind: 'snippet', id }, caret(2))).toBe(true)
    reparse()
    expect(body()).toBe(source)
    expect(drawn(editor)).toEqual(nodes)
    expect(rejected).not.toHaveBeenCalled()
  })
  it('Divider in the middle item of a list draws the list, the divider and a new list', () => {
    const { editor, bridge, reparse, body } = open('- a\n- b\n- c')
    expect(bridge.sourceCommand({ kind: 'snippet', id: 'hr' }, caret(7))).toBe(true)
    reparse()
    expect(body()).toBe('- a\n- b\n\n#line(length: 100%)\n\n- c')
    expect(drawn(editor)).toEqual(['bulletList', 'bulletList', 'horizontalRule', 'bulletList'])
    expect(editor.view.dom.querySelector('[data-source-opaque]')).toBeNull()
  })
  it('typing after Divider in the last item writes a paragraph after the divider', () => {
    const { editor, bridge, reparse, body } = open('- a')
    expect(bridge.sourceCommand({ kind: 'snippet', id: 'hr' }, caret(3))).toBe(true)
    reparse()
    type(editor, 'x'); reparse()
    expect(body()).toBe('- a\n\n#line(length: 100%)\n\nx')
    expect(drawn(editor)).toEqual(['bulletList', 'horizontalRule', 'paragraph'])
  })
  it('typing after Quote in an empty item writes inside the quote', () => {
    const { editor, bridge, reparse, body } = open('- a\n- ')
    expect(bridge.sourceCommand({ kind: 'snippet', id: 'quote' }, caret(6))).toBe(true)
    reparse()
    expect(drawn(editor)).toEqual(['bulletList', 'blockquote'])
    editor.view.dispatch(editor.state.tr.insertText('Said'))
    expect(body()).toBe('- a\n\n#quote[Said]')
  })
})
