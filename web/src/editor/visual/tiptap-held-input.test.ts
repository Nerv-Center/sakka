import { afterEach, describe, expect, it, vi } from 'vitest'
import { TextSelection } from '@tiptap/pm/state'
import type { Editor } from '@tiptap/core'
import { destroyFixtures, fixture, select, type } from './tiptap-adapter-test-support'
import { parseBody } from './syntax-test-parser'
import type { VisualEditorOptions } from './tiptap-adapter'
import type { RawSelection } from './document-types'

afterEach(destroyFixtures)

const caret = (at: number): RawSelection => ({ anchor: at, head: at, affinity: 'after' })
function open(body: string, options: VisualEditorOptions = {}) {
  const fixed = fixture(body, parseBody(body), options)
  const reparse = () => { const snapshot = fixed.session.snapshot(); return fixed.parse(parseBody(snapshot.document.body, snapshot.revision)) }
  return { ...fixed, reparse, body: () => fixed.session.snapshot().document.body }
}
type Opened = ReturnType<typeof open>
/**
 * Text as a browser types it: a cancelable `beforeinput` per character, then the insertion the browser makes when nothing
 * cancelled it. A view that is not editable takes no input, here and in the helpers below.
 */
function typeKeys(editor: Editor, text: string) {
  for (const value of text) {
    if (!editor.view.editable) return
    const event = new InputEvent('beforeinput', { inputType: 'insertText', data: value, bubbles: true, cancelable: true })
    editor.view.dom.dispatchEvent(event)
    if (!event.defaultPrevented) type(editor, value)
  }
}
/** A key as a browser sends it: a keydown, then the browser's own caret move or deletion when nothing prevented it. */
function press(editor: Editor, name: string, modifiers: { ctrlKey?: boolean; shiftKey?: boolean } = {}) {
  if (!editor.view.editable) return
  const event = new KeyboardEvent('keydown', { key: name, ...modifiers, bubbles: true, cancelable: true })
  editor.view.dom.dispatchEvent(event)
  if (event.defaultPrevented) return
  const { state } = editor, head = state.selection.head
  if (name === 'Backspace' && state.selection.empty) editor.view.dispatch(state.tr.delete(head - 1, head))
  else if (name === 'ArrowLeft' || name === 'ArrowRight') {
    const at = head + (name === 'ArrowLeft' ? -1 : 1)
    editor.view.dispatch(state.tr.setSelection(TextSelection.create(state.doc, Math.max(0, Math.min(at, state.doc.content.size)))))
  }
}
function paste(editor: Editor, text: string) {
  if (!editor.view.editable) return
  const event = new Event('paste', { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'clipboardData', { value: { getData: (kind: string) => kind === 'text/plain' ? text : '', files: [], types: ['text/plain'] } })
  editor.view.dom.dispatchEvent(event)
}
/** Parses until the view has caught up: a held step can wait for the parse of the one before it. */
function settle(fixed: Opened) { for (let round = 0; round < 8; round++) fixed.reparse() }
/**
 * The body `actions` leave when the parse arrives after each of them, as for a writer slower than the parser,
 * and when every action is sent before any parse arrives.
 */
function outcomes(body: string, start: RawSelection, actions: ((fixed: Opened) => void)[]) {
  const run = (between: boolean) => {
    const fixed = open(body)
    expect(fixed.bridge.restoreSelection(start)).toBe(true)
    for (const action of actions) { action(fixed); if (between) settle(fixed) }
    settle(fixed)
    expect(fixed.rejected).not.toHaveBeenCalled()
    return fixed.body()
  }
  return { live: run(true), held: run(false) }
}
const command = (id: string) => (fixed: Opened) => { expect(fixed.bridge.sourceCommand({ kind: 'snippet', id }, fixed.bridge.selection()!)).toBe(true) }
const typing = (text: string) => (fixed: Opened) => typeKeys(fixed.editor, text)
const pressing = (name: string, modifiers: { ctrlKey?: boolean; shiftKey?: boolean } = {}) => (fixed: Opened) => press(fixed.editor, name, modifiers)

describe('input sent while the writing view waits for a parse', () => {
  it('writes text typed straight after Bulleted list into the new item', () => {
    const { live, held } = outcomes('First\n\nSecond', caret(7), [command('ul'), typing('one')])
    expect(live).toBe('First\n\n- oneSecond')
    expect(held).toBe(live)
  })
  it.each([['Quote', 'quote'], ['Divider', 'hr']])('writes text typed straight after %s in an empty paragraph where it goes live', (_, id) => {
    const { live, held } = outcomes('First', caret(5), [pressing('Enter'), command(id), typing('one')])
    expect(live).toContain('one')
    expect(held).toBe(live)
  })
  it('writes text typed straight after a paste after the pasted text', () => {
    const { live, held } = outcomes('First', caret(5), [fixed => paste(fixed.editor, 'A\n\nB'), typing('x')])
    expect(live).toBe('FirstA\n\nBx')
    expect(held).toBe(live)
  })
  it('applies Ctrl+A and Delete pressed straight after a Backspace', () => {
    const { live, held } = outcomes('Hello world', caret(11), [pressing('Backspace'), pressing('a', { ctrlKey: true }), pressing('Delete'), typing('New')])
    expect(live).toBe('New')
    expect(held).toBe(live)
  })
  it('keeps Enter, arrows and a command in the order they were sent', () => {
    const { live, held } = outcomes('First\n\nSecond', caret(7), [command('ul'), typing('ab'), pressing('ArrowLeft'), typing('X'), pressing('Enter'), typing('c')])
    expect(held).toBe(live)
    expect(live).toContain('aX')
  })
  it('runs a toolbar command sent after held text at the caret after that text', () => {
    const { live, held } = outcomes('First\n\nSecond', caret(7), [command('ul'), typing('one'), command('quote'), typing('two')])
    expect(held).toBe(live)
  })
  it('places a click made during the wait where the writer clicked, after the held text before it', () => {
    const fixed = open('First\n\nSecond')
    fixed.bridge.restoreSelection(caret(7))
    command('ul')(fixed); typeKeys(fixed.editor, 'one')
    // The view still shows the paragraph before the list: a click at the start of "First".
    select(fixed.editor, 1)
    typeKeys(fixed.editor, 'Z')
    settle(fixed)
    expect(fixed.body()).toBe('ZFirst\n\n- oneSecond')
    expect(fixed.rejected).not.toHaveBeenCalled()
  })
  it('keeps the view editable while it waits', () => {
    const fixed = open('First\n\nSecond')
    fixed.bridge.restoreSelection(caret(7))
    command('ul')(fixed)
    expect(fixed.editor.isEditable).toBe(true)
    settle(fixed)
    expect(fixed.editor.isEditable).toBe(true)
  })
  it('resolves current() only once held input has been applied', async () => {
    const fixed = open('First\n\nSecond')
    fixed.bridge.restoreSelection(caret(7))
    command('ul')(fixed); typeKeys(fixed.editor, 'one')
    let done = false
    void fixed.bridge.current().then(() => { done = true })
    await Promise.resolve()
    expect(done).toBe(false)
    settle(fixed)
    await Promise.resolve()
    expect(done).toBe(true)
    expect(fixed.body()).toBe('First\n\n- oneSecond')
  })
  it('reports when input starts waiting and once it has all been applied', () => {
    const held = vi.fn()
    const fixed = open('First\n\nSecond', { onHeldChange: held })
    fixed.bridge.restoreSelection(caret(7))
    command('ul')(fixed)
    expect(held).not.toHaveBeenCalled()
    typeKeys(fixed.editor, 'one'); press(fixed.editor, 'Enter')
    expect(held.mock.calls).toEqual([[true]])
    settle(fixed)
    expect(held.mock.calls).toEqual([[true], [false]])
  })
  it('reports no input waiting once it is destroyed with input held', () => {
    const held = vi.fn()
    const fixed = open('First\n\nSecond', { onHeldChange: held })
    fixed.bridge.restoreSelection(caret(7))
    command('ul')(fixed); typeKeys(fixed.editor, 'one')
    fixed.bridge.destroy()
    expect(held.mock.calls).toEqual([[true], [false]])
  })
})

describe('compositions and held input', () => {
  it('keeps a composition made during the wait and writes it where it was typed', async () => {
    vi.useFakeTimers()
    const fixed = open('First\n\nSecond')
    fixed.bridge.restoreSelection(caret(7))
    command('ul')(fixed)
    fixed.editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    type(fixed.editor, 'に')
    fixed.editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { data: 'に', bubbles: true }))
    await vi.advanceTimersByTimeAsync(100)
    expect(fixed.body()).toBe('First\n\n- Second')
    settle(fixed)
    expect(fixed.body()).toBe('First\n\n- にSecond')
    expect(fixed.rejected).not.toHaveBeenCalled()
  })
  it('keeps a composition during which the source changed', async () => {
    vi.useFakeTimers()
    const { editor, session, parse, rejected } = fixture('a')
    select(editor, 2)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    type(editor, 'に')
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: { from: 0, to: 0 }, expected: '', insert: 'b' }],
      selection: caret(0), historyGroup: 'external' })
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { data: 'に', bubbles: true }))
    await vi.advanceTimersByTimeAsync(100)
    expect(session.snapshot().document.body).toBe('ba')
    expect(parse({ ...parseBody('ba', 1) })).toBe(true)
    expect(session.snapshot().document.body).toBe('baに')
    expect(rejected).not.toHaveBeenCalled()
  })
})

describe('a parse that fails while input is held', () => {
  it('reports the held text and the other edits, and applies none of them', () => {
    const discarded = vi.fn(), held = vi.fn()
    const fixed = open('First\n\nSecond', { onDiscarded: discarded, onHeldChange: held })
    fixed.bridge.restoreSelection(caret(7))
    command('ul')(fixed); typeKeys(fixed.editor, 'one'); press(fixed.editor, 'Enter'); typeKeys(fixed.editor, 'two')
    const revision = fixed.session.snapshot().revision
    fixed.parse({ revision, mode: 'source', byteLength: 16, nodes: [], diagnostics: [] })
    expect(discarded).toHaveBeenCalledWith({ text: 'one two', other: 1 })
    expect(held.mock.calls).toEqual([[true], [false]])
    expect(fixed.body()).toBe('First\n\n- Second')
    expect(fixed.editor.isEditable).toBe(false)
  })
})

describe('commands that waited for a parse', () => {
  it('links edited link text once its parse arrives, and resolves at once', async () => {
    const fixed = open('First\n\nSecond')
    expect(fixed.bridge.restoreSelection({ anchor: 0, head: 5, affinity: 'after' })).toBe(true)
    await expect(fixed.bridge.link('https://example.com', 'Start here')).resolves.toBe(true)
    settle(fixed)
    expect(fixed.body()).toBe('#link("https://example.com")[Start here]\n\nSecond')
    expect(fixed.rejected).not.toHaveBeenCalled()
  })
  const bold = (fixed: Opened) => { expect(fixed.bridge.run({ kind: 'inlineMark', mark: 'strong', action: 'toggle' })).toBe(true) }
  it('applies a second bold toggle sent before the first one is parsed', () => {
    const { live, held } = outcomes('one two', { anchor: 0, head: 3, affinity: 'after' }, [bold, bold])
    expect(live).toBe('one two')
    expect(held).toBe(live)
  })
  it('applies a heading command sent while typed escapes wait for their parse', () => {
    const heading = (fixed: Opened) => { expect(fixed.bridge.run({ kind: 'heading', level: 1 })).toBe(true) }
    const { live, held } = outcomes('Hello', caret(5), [typing('#*'), heading])
    expect(live).toBe('= Hello\\#\\*')
    expect(held).toBe(live)
  })
  it('runs Undo at once while only a parse is pending', () => {
    const fixed = open('First\n\nSecond')
    fixed.bridge.restoreSelection(caret(7))
    command('ul')(fixed)
    expect(fixed.bridge.undo()).toBe(true)
    expect(fixed.body()).toBe('First\n\nSecond')
  })
  it.each([
    ['the toolbar', (fixed: Opened) => { expect(fixed.bridge.undo()).toBe(true) }],
    ['Ctrl+Z', pressing('z', { ctrlKey: true })],
  ])('runs Undo from %s sent after held text once that text is written', (_, undo) => {
    const { live, held } = outcomes('First\n\nSecond', caret(7), [command('ul'), typing('one'), undo, typing('two')])
    expect(live).toBe('First\n\n- twoSecond')
    expect(held).toBe(live)
  })
  it('refuses input past the limit and keeps what came before', () => {
    const fixed = open('First\n\nSecond')
    fixed.bridge.restoreSelection(caret(7))
    command('ul')(fixed)
    for (let index = 0; index < 1001; index++) press(fixed.editor, 'ArrowRight')
    expect(fixed.rejected).toHaveBeenCalledTimes(1)
    expect(fixed.rejected.mock.calls[0]![0]).toMatchObject({ code: 'limit' })
    settle(fixed)
    typeKeys(fixed.editor, 'z')
    settle(fixed)
    expect(fixed.body()).toBe('First\n\n- Secondz')
  })
})
