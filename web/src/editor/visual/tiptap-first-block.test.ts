import { afterEach, describe, expect, it } from 'vitest'
import { Selection } from '@tiptap/pm/state'
import type { Editor } from '@tiptap/core'
import { destroyFixtures, fixture, key } from './tiptap-adapter-test-support'
import { parseBody } from './syntax-test-parser'

afterEach(destroyFixtures)

/** A writing view over `body` that the real parser projects, with `reparse` standing in for the syntax worker's reply. */
function open(body: string) {
  const fixed = fixture(body, parseBody(body))
  const reparse = () => { const snapshot = fixed.session.snapshot(); fixed.parse(parseBody(snapshot.document.body, snapshot.revision)) }
  return { ...fixed, reparse, body: () => fixed.session.snapshot().document.body }
}
const drawn = (editor: Editor) => { const names: string[] = []; editor.state.doc.forEach(node => names.push(node.type.name)); return names }
/** Backspace with the caret at the start of the first text block. */
function backspaceAtStart(editor: Editor) {
  editor.view.dispatch(editor.state.tr.setSelection(Selection.atStart(editor.state.doc)))
  key(editor, 'Backspace')
}
const IMPORT = '#import "sakka.typ": media\n\n'

describe('Backspace at the start of a styled first block', () => {
  it.each([
    ['a quote', '#quote[said]', 'said', 'Xsaid'],
    ['an empty quote', '#quote[]', '', 'X'],
    ['a quote written with its body in parentheses', '#quote([said])', 'said', 'Xsaid'],
    ['an empty quote written with its body in parentheses', '#quote([])', '', 'X'],
    ['a heading', '== Title', 'Title', 'XTitle'],
    ['an empty heading', '== ', '', 'X'],
    ['a quote after the hidden import', `${IMPORT}#quote[said]\n\n#media("a.png")`, `${IMPORT}said\n\n#media("a.png")`, `${IMPORT}Xsaid\n\n#media("a.png")`],
    ['a heading whose text starts like a list item', '== - x', '\\- x', 'X\\- x'],
    ['a heading whose text starts like a numbered item', '== 1. x', '1\\. x', 'X1\\. x'],
  ])('turns %s into a plain paragraph that keeps its text', (_, start, after, typed) => {
    const { editor, reparse, body, rejected } = open(start)
    backspaceAtStart(editor)
    expect(body()).toBe(after)
    reparse()
    expect(drawn(editor).filter(name => name !== 'sourceMedia')).toEqual(['paragraph'])
    expect(rejected).not.toHaveBeenCalled()
    editor.view.dispatch(editor.state.tr.insertText('X'))
    expect(body()).toBe(typed)
  })
  it('leaves an empty paragraph where an empty quote stood before more text', () => {
    const { editor, reparse, body, rejected } = open('#quote[]\n\nnext')
    backspaceAtStart(editor)
    expect(body()).toBe('\n\nnext')
    reparse()
    expect(drawn(editor)).toEqual(['paragraph', 'paragraph'])
    expect(rejected).not.toHaveBeenCalled()
    editor.view.dispatch(editor.state.tr.insertText('X'))
    expect(body()).toBe('X\n\nnext')
  })
  it.each([
    ['a heading', '= Intro\nSome text here.', 'Intro\n\nSome text here.'],
    ['a quote', '#quote[said]\nnext', 'said\n\nnext'],
    ['a heading in a body with CRLF breaks', '= Intro\r\nSome text', 'Intro\r\n\r\nSome text'],
    ['an empty heading', '= \nnext', '\n\nnext'],
  ])('keeps %s with text on the very next line its own paragraph', (_, start, after) => {
    const { editor, reparse, body, rejected } = open(start)
    backspaceAtStart(editor)
    expect(body()).toBe(after)
    reparse()
    expect(drawn(editor)).toEqual(['paragraph', 'paragraph'])
    expect(rejected).not.toHaveBeenCalled()
  })
  it('leaves a plain first paragraph as it is', () => {
    const { editor, body, rejected } = open('plain')
    backspaceAtStart(editor)
    expect(body()).toBe('plain')
    expect(rejected).not.toHaveBeenCalled()
  })
})
