import { afterEach, describe, expect, it, vi } from 'vitest'
import { AllSelection, NodeSelection } from '@tiptap/pm/state'
import { GapCursor } from '@tiptap/pm/gapcursor'
import type { Editor } from '@tiptap/core'
import { bytes, destroyFixtures, fixture, key, range, select, type } from './tiptap-adapter-test-support'
import { projectionFixture } from './test-projections'
import type { EditableNode, Projection, ProjectionNode } from './types'

afterEach(destroyFixtures)

const IMPORT = '#import "sakka.typ": media'
const opaque = (from: number, to: number): ProjectionNode => ({ kind: 'opaque', range: range(from, to), reason: 'unsupported_syntax' })
const paragraph = (from: number, to: number, text: string): EditableNode => ({ kind: 'editable', range: range(from, to), text })
const picture = (from: number, name: string): ProjectionNode => {
  const to = from + bytes(`#media("${name}")`)
  return { kind: 'editable', range: range(from, to), text: '', role: 'media', contentRange: range(to, to), capabilities: [],
    media: { call: 'media', kind: 'image', source: { value: name, valueRange: range(from + 7, to - 1) }, arguments: [], appendAt: to - 1 } }
}
/**
 * The parser's projection of a body of blank-line-separated blocks: the import block takes the blank
 * line after it, other separators are their own nodes, `#media("…")` is a picture, other calls are
 * Typst boxes and the rest prose.
 */
function parsed(body: string, revision: number): Projection {
  const nodes: ProjectionNode[] = []
  let from = 0, sakkaImport: Projection['sakkaImport']
  const parts = body.split('\n\n')
  for (const [index, part] of parts.entries()) {
    const last = index === parts.length - 1, to = from + bytes(part)
    const items = /^#import "sakka\.typ": (.+)$/.exec(part)?.[1]
    if (items && !sakkaImport) {
      const names = items.split(',').map(name => name.trim())
      sakkaImport = { range: range(from, to), itemsEnd: to, names: names.filter(name => name !== '*'), wildcard: names.includes('*') }
      nodes.push(opaque(from, last ? to : to + 2)); from = to + 2; continue
    }
    if (part.startsWith('#media(')) nodes.push(picture(from, /"([^"]*)"/.exec(part)![1]!))
    else if (part.startsWith('#')) nodes.push(opaque(from, to))
    else if (part || last) nodes.push(paragraph(from, to, part))
    if (!last) nodes.push(opaque(to, to + 2))
    from = to + 2
  }
  return { revision, mode: 'visual', byteLength: bytes(body), nodes, diagnostics: [], ...(sakkaImport ? { sakkaImport } : {}) }
}
function open(body: string) {
  const fixed = fixture(body, parsed(body, 0))
  const reparse = () => { const snapshot = fixed.session.snapshot(); fixed.parse(parsed(snapshot.document.body, snapshot.revision)) }
  return { ...fixed, reparse, body: () => fixed.session.snapshot().document.body }
}
function paste(editor: Editor, text: string) {
  const event = new Event('paste', { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'clipboardData', { value: { getData: (type: string) => type === 'text/plain' ? text : '', files: [], types: ['text/plain'] } })
  editor.view.dom.dispatchEvent(event)
}
const drawn = (editor: Editor) => { const names: string[] = []; editor.state.doc.forEach(node => names.push(node.type.name)); return names }

describe('the sakka.typ import in the writing view', () => {
  it('is not drawn and gives no block to the caret', () => {
    const { editor } = open(`${IMPORT}\n\nFirst\n\n#media("cat.png")`)
    expect(drawn(editor)).toEqual(['paragraph', 'sourceMedia'])
    expect(editor.view.dom.querySelector('[data-source-opaque]')).toBeNull()
    editor.view.dispatch(editor.state.tr.setSelection(AllSelection.atStart(editor.state.doc)))
    expect(editor.state.selection.$head.parent.textContent).toBe('First')
  })
  it('is hidden where it stands after text, and other Typst stays drawn', () => {
    const { body, projection } = projectionFixture('offsets-paragraph-before-import')
    const { editor } = fixture(body, projection)
    expect(drawn(editor)).toEqual(['paragraph', 'sourceMedia', 'sourceOpaque'])
  })
  it('Backspace at the start of the first block leaves the source as it is', () => {
    const start = `${IMPORT}\n\nFirst\n\n#media("cat.png")`, { editor, rejected, body } = open(start)
    select(editor, 1); key(editor, 'Backspace')
    expect(body()).toBe(start)
    expect(rejected).not.toHaveBeenCalled()
  })
  it('typing at the very start writes after the import', () => {
    const { editor, body } = open(`${IMPORT}\n\nFirst\n\n#media("cat.png")`)
    select(editor, 1); type(editor, 'X')
    expect(body()).toBe(`${IMPORT}\n\nXFirst\n\n#media("cat.png")`)
  })
  it('Select all and delete keeps the import and removes the rest', () => {
    const { editor, body } = open(`${IMPORT}\n\nFirst\n\n#media("cat.png")\n\nLast`)
    editor.view.dispatch(editor.state.tr.setSelection(new AllSelection(editor.state.doc))); key(editor, 'Backspace')
    expect(body()).toMatch(/^#import "sakka\.typ": media\s*$/)
  })
  it('undo after the first picture removes the import with the picture', () => {
    const { editor, bridge, session, reparse, body } = open('Text')
    select(editor, 5)
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    reparse()
    expect(body()).toBe(`${IMPORT}\n\nText\n\n#media("cat.png")\n\n`)
    expect(drawn(editor)).toEqual(['paragraph', 'sourceMedia', 'paragraph'])
    expect(session.undo()?.document.body).toBe('Text')
    reparse()
    expect(drawn(editor)).toEqual(['paragraph'])
  })
  it('deleting the only picture leaves the import, and text typed then starts a new paragraph after it', () => {
    const { editor, bridge, reparse, body, rejected } = open(`${IMPORT}\n\n#media("cat.png")`)
    expect(bridge.removeMedia(1)).toBe(true)
    expect(body()).toBe(IMPORT)
    reparse()
    expect(drawn(editor)).toEqual(['paragraph'])
    select(editor, 1); type(editor, 'Hello')
    expect(rejected).not.toHaveBeenCalled()
    expect(body()).toBe(`${IMPORT}\n\nHello`)
  })
  it('a post whose only content is the import takes a picture after it', () => {
    const { editor, bridge, body } = open(IMPORT)
    expect(drawn(editor)).toEqual(['paragraph'])
    select(editor, 1)
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    expect(body()).toBe(`${IMPORT}\n\n#media("cat.png")\n\n`)
  })
  it('a post whose only content is the import refuses a heading that would join the import line', () => {
    const { editor, bridge, body, rejected } = open(IMPORT)
    select(editor, 1)
    bridge.run({ kind: 'heading', level: 1 })
    expect(body()).toBe(IMPORT)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
  })
  it('a picture moved by deleting it and inserting it elsewhere keeps the one import', () => {
    const { editor, bridge, reparse, body } = open(`${IMPORT}\n\nFirst\n\n#media("cat.png")\n\nLast`)
    expect(bridge.removeMedia(3)).toBe(true)
    reparse()
    select(editor, 1)
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    expect(body()).toBe(`${IMPORT}\n\n#media("cat.png")\n\nFirst\n\nLast`)
  })
  it('refuses a join that would delete the import while a picture still needs it', () => {
    const start = `Hi\n\n${IMPORT}\n\nText\n\n#media("cat.png")`, { editor, rejected, body } = open(start)
    const text = editor.state.doc.child(0).nodeSize
    select(editor, text + 1); key(editor, 'Backspace')
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
    expect(body()).toBe(start)
  })
  it('focus at the start of a post that opens with a picture puts the caret at the first text, where typing writes', () => {
    const start = `${IMPORT}\n\n#media("cat.png")\n\nText`, { editor, bridge, body, rejected } = open(start)
    select(editor, editor.state.doc.child(0).nodeSize + 3)
    bridge.focus('start')
    expect(editor.state.selection).not.toBeInstanceOf(NodeSelection)
    expect(editor.state.selection.$head.parent.type.name).toBe('paragraph')
    expect(editor.state.selection.$head.parent.textContent).toBe('Text')
    expect(editor.state.selection.$head.parentOffset).toBe(0)
    type(editor, 'X')
    expect(rejected).not.toHaveBeenCalled()
    expect(body()).toBe(`${IMPORT}\n\n#media("cat.png")\n\nXText`)
  })
  it('focus at the start of a post holding only a picture selects nothing Backspace would remove', () => {
    const start = `${IMPORT}\n\n#media("cat.png")`, { editor, bridge, body } = open(start)
    bridge.focus('start')
    expect(editor.state.selection).not.toBeInstanceOf(NodeSelection)
    key(editor, 'Backspace'); key(editor, 'Delete')
    expect(body()).toBe(start)
  })
  it('text typed at the start of a post holding only a picture becomes a paragraph before it, key after key', () => {
    const start = `${IMPORT}\n\n#media("cat.png")`, { editor, bridge, body, rejected, session } = open(start)
    bridge.focus('start')
    expect(editor.state.selection).toBeInstanceOf(GapCursor)
    type(editor, 'H'); type(editor, 'i')
    expect(rejected).not.toHaveBeenCalled()
    expect(body()).toBe(`${IMPORT}\n\nHi\n\n#media("cat.png")`)
    expect(drawn(editor)).toEqual(['paragraph', 'sourceMedia'])
    expect(editor.state.selection.$head.parent.textContent).toBe('Hi')
    expect(session.undo()?.document.body).toBe(start)
    expect(drawn(editor)).toEqual(['sourceMedia'])
  })
  it('a key typed into a paragraph encodes the body no more often with the import than without it', () => {
    const encodes = (start: string) => {
      const { editor } = open(start), encode = vi.spyOn(TextEncoder.prototype, 'encode')
      try {
        select(editor, editor.state.doc.content.size - 1); type(editor, 'X')
        return encode.mock.calls.filter(([text]) => text === start).length
      } finally { encode.mockRestore() }
    }
    expect(encodes(`${IMPORT}\n\nFirst\n\nText`)).toBe(encodes(`Intro\n\nFirst\n\nText`))
  })
  it('text typed at a caret after a closing picture becomes a paragraph after it', () => {
    const { editor, body, rejected } = open(`${IMPORT}\n\n#media("cat.png")`)
    editor.view.dispatch(editor.state.tr.setSelection(new GapCursor(editor.state.doc.resolve(editor.state.doc.content.size))))
    type(editor, 'Hi')
    expect(rejected).not.toHaveBeenCalled()
    expect(body()).toBe(`${IMPORT}\n\n#media("cat.png")\n\nHi`)
  })
  it('Enter at the start of a post holding only a picture opens a paragraph before it, and text typed there goes in it', () => {
    const start = `${IMPORT}\n\n#media("cat.png")`, { editor, bridge, body, rejected, session } = open(start)
    bridge.focus('start')
    expect(editor.state.selection).toBeInstanceOf(GapCursor)
    key(editor, 'Enter')
    expect(drawn(editor)).toEqual(['paragraph', 'sourceMedia'])
    expect(body()).toBe(start)
    type(editor, 'Hi')
    expect(rejected).not.toHaveBeenCalled()
    expect(body()).toBe(`${IMPORT}\n\nHi\n\n#media("cat.png")`)
    expect(session.undo()?.document.body).toBe(start)
    expect(drawn(editor)).toEqual(['sourceMedia'])
  })
  it('paste at the start of a post holding only a picture pastes a paragraph before it', () => {
    const start = `${IMPORT}\n\n#media("cat.png")`, { editor, bridge, body, rejected } = open(start)
    bridge.focus('start')
    paste(editor, 'Hi')
    expect(rejected).not.toHaveBeenCalled()
    expect(body()).toBe(`${IMPORT}\n\nHi\n\n#media("cat.png")`)
  })
  it.each([
    ['one line', 'Hello', `${IMPORT}\n\nHello`],
    ['two paragraphs', 'One\n\nTwo', `${IMPORT}\n\nOne\n\nTwo`],
  ])('pasting %s into a post holding only the import writes it on a line of its own', (_, text, expected) => {
    const { editor, body, rejected } = open(IMPORT)
    select(editor, 1); paste(editor, text)
    expect(rejected).not.toHaveBeenCalled()
    expect(body()).toBe(expected)
  })
  it.each([
    ['a name it imports', 'accordion', '#accordion("Q", [A])'],
    ['a wildcard import', '*', '#spoiler[Both guards]'],
    ['a show rule', 'spoiler', '#show: spoiler'],
    ['a binding', 'media', '#let pic = media("a.png")'],
    ['a code block', 'accordion', '#{ accordion("Q", [A]) }'],
  ])('refuses a join that would delete the import while a call still needs %s', (_, items, call) => {
    const start = `Intro\n\n#import "sakka.typ": ${items}\n\nMore\n\n${call}`, { editor, rejected, body } = open(start)
    expect(drawn(editor)).toEqual(['paragraph', 'paragraph', 'sourceOpaque'])
    select(editor, editor.state.doc.child(0).nodeSize + 1); key(editor, 'Backspace')
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
    expect(body()).toBe(start)
  })
  it('a picture inserted above an import that follows text moves that import to the top', () => {
    const { editor, bridge, reparse, body, rejected } = open(`Hi\n\n${IMPORT}\n\nText`)
    select(editor, 3)
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    expect(rejected).not.toHaveBeenCalled()
    expect(body()).toBe(`${IMPORT}\n\nHi\n\n#media("cat.png")\n\nText`)
    reparse()
    expect(drawn(editor)).toEqual(['paragraph', 'sourceMedia', 'paragraph'])
  })
  it('a picture inserted right above an import that ends the body moves it without leaving blank lines', () => {
    const { editor, bridge, body } = open(`Hi\n\n${IMPORT}`)
    select(editor, 3)
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    expect(body()).toBe(`${IMPORT}\n\nHi\n\n#media("cat.png")`)
  })
  it('a picture inserted above an import that follows text keeps the other names the import lists', () => {
    const { editor, bridge, body } = open(`Hi\n\n#import "sakka.typ": accordion\n\nText\n\n#accordion("Q", [A])`)
    select(editor, 3)
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    expect(body()).toBe(`#import "sakka.typ": accordion, media\n\nHi\n\n#media("cat.png")\n\nText\n\n#accordion("Q", [A])`)
  })
  it('a toolbar command goes through the import guard', () => {
    const start = `${IMPORT}\n\nText`, { bridge, body, rejected } = open(start)
    const end = bytes(IMPORT)
    // Quote writes at the caret, here on the import's line; Divider would go on lines of its own below it.
    expect(bridge.sourceCommand({ kind: 'snippet', id: 'quote' }, { anchor: end, head: end, affinity: 'after' })).toBe(false)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
    expect(body()).toBe(start)
  })
  it('a selected picture deleted keeps the import, still hidden, and Backspace at the start then leaves it', () => {
    const { editor, body, reparse, rejected } = open(`${IMPORT}\n\nFirst\n\n#media("cat.png")`)
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, editor.state.doc.child(0).nodeSize)))
    key(editor, 'Delete')
    expect(body()).toBe(`${IMPORT}\n\nFirst`)
    reparse()
    expect(drawn(editor)).toEqual(['paragraph'])
    expect(editor.view.dom.querySelector('[data-source-opaque]')).toBeNull()
    expect(editor.state.doc.textContent).toBe('First')
    select(editor, 1); key(editor, 'Backspace')
    expect(body()).toBe(`${IMPORT}\n\nFirst`)
    expect(rejected).not.toHaveBeenCalled()
  })
})
