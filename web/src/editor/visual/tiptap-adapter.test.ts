import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Editor } from '@tiptap/core'
import { NodeSelection } from '@tiptap/pm/state'
import { config, mount, type VueWrapper } from '@vue/test-utils'
import { nextTick } from 'vue'
import VisualDocument from '../../components/editor/VisualDocument.vue'
import { modKey } from './shortcut-keys'
import { testMedia } from './test-labels'
import { projectionFixture } from './test-projections'
import { destroyFixtures, fixture, key, prose, range, select, type } from './tiptap-adapter-test-support'
import type { EditableNode, LiteralRun, Projection } from './types'
import { inlineNodes, verifyRun } from './projection'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
const wrappers: VueWrapper[] = []
afterEach(() => { for (const wrapper of wrappers.splice(0)) wrapper.unmount(); destroyFixtures() })
function ctrl(editor: Editor, name: string) { editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: name, ctrlKey: true, bubbles: true, cancelable: true })) }
function paste(editor: Editor, text: string, html = '', files = false): Event {
  const event = new Event('paste', { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'clipboardData', { value: { getData: (type: string) => type === 'text/html' ? html : type === 'text/plain' ? text : '',
    files: files ? [new File(['x'], 'x.png')] : [], types: files ? ['Files'] : ['text/plain', 'text/html'] } })
  editor.view.dom.dispatchEvent(event)
  return event
}

describe('canonical-source visual editor bridge', () => {
  it('types into a new empty document immediately and commits before the view update', () => {
    const { editor, session } = fixture('')
    const observed: string[] = []
    editor.on('update', () => observed.push(session.snapshot().document.body))
    type(editor, 'Hello')
    expect(session.snapshot().document.body).toBe('Hello')
    expect(editor.getText()).toBe('Hello')
    expect(observed).toEqual(['Hello'])
  })
  it('accepts successive literal transactions while parsing lags and rejects an old reply', () => {
    const { editor, session, bridge, parse } = fixture()
    select(editor, 6)
    type(editor, '#'); type(editor, '😀'); type(editor, '*')
    expect(session.snapshot().document.body).toBe('Hello\\#😀\\*')
    expect(editor.getText()).toBe('Hello#😀*')
    expect(editor.state.selection.head).toBe(10)
    expect(parse(prose('Hello', 0))).toBe(false)
    expect(editor.getText()).toBe('Hello#😀*')
    expect(editor.state.selection.head).toBe(10)
    expect(bridge.undo()).toBe(true)
    expect(session.snapshot().document.body).toBe('Hello')
    expect(editor.getText()).toBe('Hello')
    expect(bridge.redo()).toBe(true)
    expect(editor.getText()).toBe('Hello#😀*')
  })
  it('retains atomic expressions beside editable words and rejects replacing the atom', () => {
    const body = 'left #custom(9) right'
    const node: EditableNode = { kind: 'editable', range: range(0, 21), text: 'left ￼ right', capabilities: ['replace'], children: [
      { kind: 'text', range: range(0, 5), text: 'left ', marks: [], maps: [{ kind: 'identity', range: range(0, 5), display: range(0, 5) }] },
      { kind: 'opaque', range: range(5, 15), reason: 'unsupported_syntax' },
      { kind: 'text', range: range(15, 21), text: ' right', marks: [], maps: [{ kind: 'identity', range: range(15, 21), display: range(0, 6) }] },
    ] }
    const { editor, session, rejected } = fixture(body, { ...prose(body), nodes: [node] })
    select(editor, 1, 5); type(editor, 'changed')
    expect(session.snapshot().document.body).toBe('changed #custom(9) right')
    const atom = editor.state.doc.child(0).child(1)
    expect(atom.isAtom).toBe(true)
    const before = session.snapshot(), selection = editor.state.selection
    editor.view.dispatch(editor.state.tr.delete(9, 10))
    expect(session.snapshot()).toEqual(before)
    expect(editor.state.selection.eq(selection)).toBe(true)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
  })
  it('updates opaque source actions after formatting splits a neighboring literal run', () => {
    const body = 'left #custom(9) right'
    const node: EditableNode = { kind: 'editable', range: range(0, 21), text: 'left ￼ right', children: [
      { kind: 'text', range: range(0, 5), text: 'left ', marks: [], maps: [{ kind: 'identity', range: range(0, 5), display: range(0, 5) }] },
      { kind: 'opaque', range: range(5, 15), reason: 'unsupported_syntax' },
      { kind: 'text', range: range(15, 21), text: ' right', marks: [], maps: [{ kind: 'identity', range: range(15, 21), display: range(0, 6) }] },
    ] }
    const { editor, bridge, session } = fixture(body, { ...prose(body), nodes: [node] })
    select(editor, 1, 5)
    expect(bridge.run({ kind: 'inlineMark', mark: 'strong', action: 'add' })).toBe(true)
    expect(session.snapshot().document.body).toBe('*left* #custom(9) right')
    const atom = editor.state.doc.child(0).child(2)
    expect(bridge.requestSource(Number(atom.attrs.block), Number(atom.attrs.inline))).toEqual(range(7, 17))
  })
  it('rejects a mark command whose editor schema would discard an existing source mark', () => {
    const body = '*ab*'
    const node: EditableNode = { kind: 'editable', range: range(0, 4), text: 'ab', children: [{ kind: 'text', range: range(1, 3), text: 'ab',
      marks: [{ kind: 'strong', range: range(0, 4), contentRange: range(1, 3) }], maps: [{ kind: 'identity', range: range(1, 3), display: range(0, 2) }] }] }
    const { editor, bridge, session } = fixture(body, { ...prose(body), nodes: [node] })
    select(editor, 1, 3)
    const selected = editor.state.selection
    expect(bridge.run({ kind: 'inlineMark', mark: 'code', action: 'add' })).toBe(false)
    expect(session.snapshot().document.body).toBe(body)
    expect(editor.state.selection.eq(selected)).toBe(true)
    expect(editor.state.doc.child(0).firstChild?.marks.map(mark => mark.type.name)).toEqual(['bold'])
  })
  it('focuses with the caret at the start of the body when asked', () => {
    const { editor, bridge } = fixture('Hello')
    select(editor, 4)
    bridge.focus('start')
    expect(bridge.selection()).toEqual({ anchor: 0, head: 0, affinity: 'after' })
    expect(editor.view.hasFocus()).toBe(true)
    type(editor, 'X')
    expect(editor.state.doc.textContent).toBe('XHello')
  })
  it('writes a typed trailing space plainly when Shift+Enter follows it', () => {
    const body = 'The boats leave early.\n\nNext.'
    const { editor, session, rejected, parse, bridge } = fixture(body, { revision: 0, mode: 'visual', byteLength: 29, diagnostics: [], nodes: [
      { kind: 'editable', range: range(0, 22), text: 'The boats leave early.' }, { kind: 'opaque', range: range(22, 24), reason: 'paragraph_separator' },
      { kind: 'editable', range: range(24, 29), text: 'Next.' }] })
    select(editor, 23); type(editor, ' ')
    expect(session.snapshot().document.body).toBe('The boats leave early.\\u{20}\n\nNext.')
    parse({ revision: session.snapshot().revision, mode: 'visual', byteLength: 35, diagnostics: [], nodes: [
      { kind: 'editable', range: range(0, 28), text: 'The boats leave early. ', children: [{ kind: 'text', range: range(0, 28), text: 'The boats leave early. ', marks: [],
        maps: [{ kind: 'identity', range: range(0, 22), display: range(0, 22) }, { kind: 'escape', range: range(22, 28), display: range(22, 23) }] }] },
      { kind: 'opaque', range: range(28, 30), reason: 'paragraph_separator' }, { kind: 'editable', range: range(30, 35), text: 'Next.' }] })
    key(editor, 'Enter', true)
    expect(rejected).not.toHaveBeenCalled()
    expect(session.snapshot().document.body).toBe('The boats leave early. #linebreak()\n\nNext.')
    // The view shows the result without a parse, with source maps that match the new body exactly.
    const shown = bridge.frame.projection.nodes[0] as EditableNode, raw = new TextEncoder().encode(session.snapshot().document.body)
    expect(inlineNodes(shown).filter((child): child is LiteralRun => child.kind === 'text').every(run => verifyRun(run, raw))).toBe(true)
    // A key that changes the text before the break is planned on those maps.
    select(editor, 1); type(editor, 'X')
    expect(session.snapshot().document.body).toBe('XThe boats leave early. #linebreak()\n\nNext.')
    select(editor, 26)
    type(editor, 'Tides')
    expect(session.snapshot().document.body).toBe('XThe boats leave early. #linebreak()Tides\n\nNext.')
  })
  it('uses paragraph and forced-break source syntax for Enter and Shift+Enter', () => {
    const paragraph = fixture('ab'), line = fixture('ab')
    select(paragraph.editor, 2); key(paragraph.editor, 'Enter')
    expect(paragraph.session.snapshot().document.body).toBe('a\n\nb')
    expect(paragraph.editor.state.doc.childCount).toBe(2)
    select(line.editor, 2); key(line.editor, 'Enter', true)
    expect(line.session.snapshot().document.body).toBe('a#linebreak()b')
    expect(line.editor.state.doc.child(0).child(1).type.name).toBe('hardBreak')
  })
  it('keeps typing after a paragraph split or line break while the parser is delayed', () => {
    const paragraph = fixture('ab'), line = fixture('ab')
    select(paragraph.editor, 2); key(paragraph.editor, 'Enter'); type(paragraph.editor, '#')
    expect(paragraph.session.snapshot().document.body).toBe('a\n\n\\#b')
    expect(paragraph.editor.isEditable).toBe(true)
    expect(paragraph.editor.state.doc.child(1).textContent).toBe('#b')
    select(line.editor, 2); key(line.editor, 'Enter', true); type(line.editor, '*')
    expect(line.session.snapshot().document.body).toBe('a#linebreak()\\*b')
    expect(line.editor.isEditable).toBe(true)
  })
  it('keeps empty paragraphs typable and caches structural edits for shared redo', () => {
    const { editor, session, bridge } = fixture('a')
    select(editor, 2); key(editor, 'Enter'); type(editor, 'b')
    expect(session.snapshot().document.body).toBe('a\n\nb')
    expect(bridge.undo()).toBe(true)
    expect(editor.state.doc.childCount).toBe(2)
    expect(editor.state.doc.child(1).textContent).toBe('')
    expect(bridge.undo()).toBe(true)
    expect(editor.getText()).toBe('a')
    expect(bridge.redo()).toBe(true)
    expect(editor.state.doc.childCount).toBe(2)
    expect(bridge.redo()).toBe(true)
    expect(editor.state.doc.child(1).textContent).toBe('b')
  })
  it('retains a blank paragraph caret when the authoritative CST reply arrives', () => {
    const { editor, session, bridge, parse } = fixture('a')
    select(editor, 2); key(editor, 'Enter')
    const selected = editor.state.selection
    const parsed: Projection = { revision: 1, mode: 'visual', byteLength: 3, diagnostics: [], nodes: [
      { kind: 'editable', range: range(0, 1), text: 'a' }, { kind: 'opaque', range: range(1, 3), reason: 'unsupported_syntax' },
      { kind: 'editable', range: range(3, 3), text: '' },
    ] }
    expect(parse(parsed)).toBe(true)
    expect(editor.state.selection.eq(selected)).toBe(true)
    expect(bridge.selection()).toEqual({ anchor: 3, head: 3, affinity: 'after' })
    type(editor, 'b')
    expect(session.snapshot().document.body).toBe('a\n\nb')
    expect(editor.state.doc.child(1).textContent).toBe('b')
  })
  it('keeps exact maps after heading and partial formatting commands', () => {
    const heading = fixture('Hello')
    expect(heading.bridge.run({ kind: 'heading', level: 2 })).toBe(true)
    select(heading.editor, 6); type(heading.editor, '!')
    expect(heading.session.snapshot().document.body).toBe('== Hello!')
    const marked = fixture('Hi all')
    select(marked.editor, 4, 7)
    expect(marked.bridge.run({ kind: 'inlineMark', mark: 'strong', action: 'add' })).toBe(true)
    select(marked.editor, 5); type(marked.editor, '#')
    expect(marked.session.snapshot().document.body).toBe('Hi *a\\#ll*')
    expect(marked.editor.state.doc.child(0).child(1).marks[0]?.type.name).toBe('bold')
  })
  it('types outside a literal link at its non-inclusive start and end boundaries', () => {
    const { editor, session, bridge } = fixture('link')
    select(editor, 1, 5)
    expect(bridge.run({ kind: 'link', href: 'https://example.test' })).toBe(true)
    select(editor, 5); type(editor, '!')
    expect(session.snapshot().document.body).toBe('#link("https://example.test")[link]!')
    expect(editor.state.doc.child(0).lastChild?.marks.length).toBe(0)
    select(editor, 1); type(editor, '>')
    expect(session.snapshot().document.body).toBe('>#link("https://example.test")[link]!')
    expect(editor.state.doc.child(0).firstChild?.marks.length).toBe(0)
  })
  it('maps a replaced supplementary scalar without splitting its UTF-16 pair', () => {
    const { editor, session } = fixture('😀😀')
    select(editor, 1, 3); type(editor, '😁')
    expect(session.snapshot().document.body).toBe('😁😀')
    expect(editor.getText()).toBe('😁😀')
  })
  it('preserves code as literal text when removing its mark and typing again', () => {
    const body = '`#x`'
    const node: EditableNode = { kind: 'editable', range: range(0, 4), text: '#x', children: [{ kind: 'text', range: range(1, 3), text: '#x',
      marks: [{ kind: 'code', range: range(0, 4), contentRange: range(1, 3) }], maps: [{ kind: 'identity', range: range(1, 3), display: range(0, 2) }] }] }
    const { editor, session, bridge } = fixture(body, { ...prose(body), nodes: [node] })
    select(editor, 1, 3)
    expect(bridge.run({ kind: 'inlineMark', mark: 'code', action: 'remove' })).toBe(true)
    expect(session.snapshot().document.body).toBe('\\#x')
    select(editor, 3); type(editor, '*')
    expect(session.snapshot().document.body).toBe('\\#x\\*')
    expect(editor.getText()).toBe('#x*')
  })
  it('ignores formatting without selected text and leaves no uncommitted stored marks', () => {
    const { editor, session, rejected } = fixture('a')
    select(editor, 2)
    editor.commands.toggleBold()
    expect(editor.state.storedMarks?.map(mark => mark.type.name) ?? []).toEqual([])
    expect(rejected).not.toHaveBeenCalled()
    type(editor, 'b')
    expect(session.snapshot().document.body).toBe('ab')
  })
  it('preserves a formatting scope across an explicit line break and immediate typing', () => {
    const body = '*ab*'
    const node: EditableNode = { kind: 'editable', range: range(0, 4), text: 'ab', children: [{ kind: 'text', range: range(1, 3), text: 'ab',
      marks: [{ kind: 'strong', range: range(0, 4), contentRange: range(1, 3) }], maps: [{ kind: 'identity', range: range(1, 3), display: range(0, 2) }] }] }
    const { editor, session } = fixture(body, { ...prose(body), nodes: [node] })
    select(editor, 2); key(editor, 'Enter', true); type(editor, '#')
    expect(session.snapshot().document.body).toBe('*a#linebreak()\\#b*')
    expect(editor.state.doc.child(0).lastChild?.marks.map(mark => mark.type.name)).toEqual(['bold'])
  })
  it('preserves mixed EOL and comment bytes through the actual editor transaction', () => {
    const body = 'a\r\nb/*keep*/c\n\nlast'
    const node: EditableNode = { kind: 'editable', range: range(0, 13), text: 'a bc', capabilities: ['replace'], trivia: [range(4, 12)], children: [
      { kind: 'text', range: range(0, 4), text: 'a b', marks: [], maps: [
        { kind: 'identity', range: range(0, 1), display: range(0, 1) }, { kind: 'space', range: range(1, 3), display: range(1, 2) }, { kind: 'identity', range: range(3, 4), display: range(2, 3) }] },
      { kind: 'text', range: range(12, 13), text: 'c', marks: [], maps: [{ kind: 'identity', range: range(12, 13), display: range(0, 1) }] },
    ] }
    const { editor, session } = fixture(body, { ...prose(body), nodes: [node, { kind: 'opaque', range: range(13, 15), reason: 'unsupported_syntax' }, { kind: 'editable', range: range(15, 19), text: 'last' }] })
    select(editor, 3, 4); type(editor, 'β')
    expect(session.snapshot().document.body).toBe('a\r\nβ/*keep*/c\n\nlast')
    select(editor, 3, 5); type(editor, 'lost')
    expect(session.snapshot().document.body).toBe('a\r\nβ/*keep*/c\n\nlast')
    expect(session.snapshot().document.frontmatter.raw).toBe('unknown = 1\r\n')
  })
  it('uses one chronological source history across visual and source transactions', () => {
    const { editor, session, bridge, parse } = fixture('a')
    select(editor, 2); type(editor, 'b')
    session.transact({ baseRevision: 1, origin: 'source', edits: [{ range: range(2, 2), expected: '', insert: 'c' }],
      selection: { anchor: 2, head: 2, affinity: 'after' }, historyGroup: 'source-command' })
    parse(prose('abc', 2)); select(editor, 4); type(editor, 'd')
    for (const expected of ['abc', 'ab', 'a']) {
      editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: 'z', ctrlKey: true, bubbles: true, cancelable: true }))
      expect(session.snapshot().document.body).toBe(expected)
      expect(editor.getText()).toBe(expected)
    }
    for (const expected of ['ab', 'abc', 'abcd']) { expect(bridge.redo()).toBe(true); expect(editor.getText()).toBe(expected) }
    expect(editor.extensionManager.extensions.some(extension => extension.name === 'undoRedo')).toBe(false)
  })
  it('restores a raw selection across Unicode and an unchanged parser response', () => {
    const { editor, bridge, parse } = fixture('a😀b')
    expect(bridge.restoreSelection({ anchor: 1, head: 5, affinity: 'after' })).toBe(true)
    expect(editor.state.selection.from).toBe(2)
    expect(editor.state.selection.to).toBe(4)
    expect(bridge.selection()).toEqual({ anchor: 1, head: 5, affinity: 'after' })
    expect(parse(prose('a😀b'))).toBe(true)
    expect(editor.state.selection.from).toBe(2)
    expect(editor.state.selection.to).toBe(4)
  })
  it('round-trips restored raw carets at non-inclusive link boundaries', () => {
    const body = '#link("https://example.test")[abc]', start = body.indexOf('[') + 1, end = body.length - 1
    const node: EditableNode = { kind: 'editable', range: range(0, body.length), text: 'abc', children: [{ kind: 'text', range: range(start, end), text: 'abc',
      marks: [{ kind: 'link', range: range(0, body.length), contentRange: range(start, end), href: 'https://example.test' }], maps: [{ kind: 'identity', range: range(start, end), display: range(0, 3) }] }] }
    const projection = { ...prose(body), nodes: [node] }, { editor, session, bridge, parse } = fixture(body, projection)
    const selected = { anchor: start, head: start, affinity: 'after' as const }
    expect(bridge.restoreSelection(selected)).toBe(true)
    expect(bridge.selection()).toEqual(selected)
    parse(projection)
    expect(bridge.selection()).toEqual(selected)
    type(editor, 'X')
    expect(session.snapshot().document.body).toBe('#link("https://example.test")[Xabc]')
    const last = { anchor: end + 1, head: end + 1, affinity: 'before' as const }
    expect(bridge.restoreSelection(last)).toBe(true)
    expect(bridge.selection()).toEqual(last)
    type(editor, 'Y')
    expect(session.snapshot().document.body).toBe('#link("https://example.test")[XabcY]')
  })
  it('refuses deleting the space after bold text inside one run', () => {
    // `*b*c` would read the closing `*` as text.
    const { body, projection } = projectionFixture('short-bold-then-word')
    const { editor, session, rejected } = fixture(body, projection)
    select(editor, 3)
    const before = editor.state.doc
    // The transaction the browser's Backspace makes for the space, which lies inside the run ` c`.
    editor.view.dispatch(editor.state.tr.delete(2, 3))
    expect(session.snapshot().document.body).toBe('*b* c')
    expect(editor.getText()).toBe('b c')
    expect(editor.state.doc.eq(before)).toBe(true)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
  })
  it('rejects unsupported structural transactions without source or cursor loss', () => {
    const { editor, session, rejected } = fixture()
    select(editor, 3)
    const before = editor.state.doc, selection = editor.state.selection
    editor.commands.toggleBulletList()
    expect(session.snapshot().document.body).toBe('Hello')
    expect(editor.state.doc.eq(before)).toBe(true)
    expect(editor.state.selection.eq(selection)).toBe(true)
    expect(rejected).toHaveBeenCalled()
  })
  it('toggles bold across runs with Ctrl+B and removes it again after the parse', () => {
    const { body, projection } = projectionFixture('italic-in-paragraph')
    const { editor, session, parse, rejected } = fixture(body, projection)
    // "ab " and the italic "cd".
    select(editor, 1, 6); ctrl(editor, 'b')
    expect(session.snapshot().document.body).toBe('*ab *_*cd*_ ef')
    expect(editor.state.doc.child(0).child(1).marks.map(mark => mark.type.name)).toEqual(['bold', 'italic'])
    expect([editor.state.selection.from, editor.state.selection.to]).toEqual([1, 6])
    expect(parse({ ...projectionFixture('bold-across-italic').projection, revision: 1 })).toBe(true)
    ctrl(editor, 'b')
    expect(session.snapshot().document.body).toBe(body)
    expect(rejected).not.toHaveBeenCalled()
  })
  it('italicises with Ctrl+I and leaves Ctrl+Shift+B to the editor', () => {
    const { editor, session } = fixture('one two')
    select(editor, 1, 4); ctrl(editor, 'i')
    expect(session.snapshot().document.body).toBe('_one_ two')
    editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: 'B', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }))
    expect(session.snapshot().document.body).toBe('_one_ two')
  })
  it('Ctrl+B on a selected space inside bold changes nothing and reports nothing', () => {
    const { body, projection } = projectionFixture('bold-pair-merged')
    const { editor, session, rejected } = fixture(body, projection)
    select(editor, 2, 3); ctrl(editor, 'b')
    expect(session.snapshot().document.body).toBe(body)
    expect(rejected).not.toHaveBeenCalled()
  })
  it.each(['b', 'i'])('Ctrl+%s without selected text changes nothing and reports nothing', name => {
    const { editor, session, rejected } = fixture('one two')
    select(editor, 2, 2); ctrl(editor, name)
    expect(session.snapshot().document.body).toBe('one two')
    expect(rejected).not.toHaveBeenCalled()
  })
  it('Bold on a selected picture changes nothing and reports nothing', () => {
    const { body, projection } = projectionFixture('media-edit-text-after')
    const { editor, session, bridge, rejected } = fixture(body, projection)
    let picture = -1
    editor.state.doc.descendants((node, at) => { if (node.type.name === 'sourceMedia') picture = at })
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, picture)))
    expect(bridge.run({ kind: 'inlineMark', mark: 'strong', action: 'toggle' })).toBe(false)
    expect(session.snapshot().document.body).toBe(body)
    expect(rejected).not.toHaveBeenCalled()
  })
  it('Mod-b uses Cmd on macOS', () => {
    const control = new KeyboardEvent('keydown', { key: 'b', ctrlKey: true }), command = new KeyboardEvent('keydown', { key: 'b', metaKey: true })
    expect([modKey(control), modKey(command)]).toEqual([true, false])
    // The editor's own keymap reads the platform once when it loads, so Ctrl+B on a stubbed
    // Mac still reaches it; Cmd+B shows that this handler follows the platform.
    const platform = vi.spyOn(navigator, 'platform', 'get').mockReturnValue('MacIntel')
    try {
      expect([modKey(control), modKey(command)]).toEqual([false, true])
      const { editor, session } = fixture('one two')
      select(editor, 1, 4)
      editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: 'b', metaKey: true, bubbles: true, cancelable: true }))
      expect(session.snapshot().document.body).toBe('*one* two')
    } finally { platform.mockRestore() }
  })
  it('reports a mark edit refused inside a word', () => {
    const { editor, session, bridge, rejected } = fixture('abc')
    select(editor, 2, 3)
    expect(bridge.run({ kind: 'inlineMark', mark: 'strong', action: 'toggle' })).toBe(false)
    expect(session.snapshot().document.body).toBe('abc')
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
  })
  it('routes formatting through guarded source edits instead of serializing the document', () => {
    const { editor, session, bridge } = fixture('Hello')
    select(editor, 1, 6)
    expect(bridge.run({ kind: 'inlineMark', mark: 'strong', action: 'add' })).toBe(true)
    expect(session.snapshot().document.body).toBe('*Hello*')
    expect(editor.state.doc.child(0).child(0).marks[0]?.type.name).toBe('bold')
    expect(session.undo()?.document.body).toBe('Hello')
  })
})

describe('paste', () => {
  const html = '<p><b>x</b></p><p>y</p>'
  it('pastes HTML paragraphs and formatting at the caret as one undo step', () => {
    const { editor, session, rejected } = fixture('A B')
    select(editor, 3)
    expect(paste(editor, 'x\ny', html).defaultPrevented).toBe(true)
    expect(session.snapshot().document.body).toBe('A *x*\n\nyB')
    // The caret sits after the pasted content, before the text that followed it.
    expect(editor.state.doc.childCount).toBe(2)
    expect(editor.state.selection.head).toBe(editor.state.doc.child(0).nodeSize + 2)
    expect(rejected).not.toHaveBeenCalled()
    expect(session.undo()?.document.body).toBe('A B')
  })
  // A heading tells the modes apart: formatted writes `== `, plain writes a paragraph.
  const blocks = '<p>x</p><h2>y</h2>'
  const shortcut = () => new KeyboardEvent('keydown', { key: 'V', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true })
  it('Ctrl+Shift+V pastes plain text even when HTML is present', () => {
    const { editor, session } = fixture('AB')
    select(editor, 2)
    const event = shortcut()
    editor.view.dom.dispatchEvent(event)
    // The browser's own paste follows the shortcut.
    expect(event.defaultPrevented).toBe(false)
    paste(editor, 'x\ny', blocks)
    expect(session.snapshot().document.body).toBe('Ax\n\nyB')
  })
  it('the paste after a plain paste is formatted again', () => {
    const { editor, session, parse } = fixture('AB')
    select(editor, 2)
    editor.view.dom.dispatchEvent(shortcut())
    paste(editor, 'x\ny', blocks)
    expect(session.snapshot().document.body).toBe('Ax\n\nyB')
    expect(parse({ revision: 1, mode: 'visual', byteLength: 6, diagnostics: [], nodes: [{ kind: 'editable', range: range(0, 2), text: 'Ax' },
      { kind: 'opaque', range: range(2, 4), reason: 'paragraph_separator' }, { kind: 'editable', range: range(4, 6), text: 'yB' }] })).toBe(true)
    select(editor, 1)
    paste(editor, 'z\nw', '<p>z</p><h2>w</h2>')
    expect(session.snapshot().document.body).toBe('z\n\n== wAx\n\nyB')
  })
  it('a key after Ctrl+Shift+V clears the plain paste', () => {
    const { editor, session } = fixture('A B')
    select(editor, 3)
    editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: 'v', ctrlKey: true, shiftKey: true, bubbles: true, cancelable: true }))
    key(editor, 'ArrowLeft'); select(editor, 3)
    paste(editor, 'x\ny', html)
    expect(session.snapshot().document.body).toBe('A *x*\n\nyB')
  })
  it('a mouse press or leaving the editor after Ctrl+Shift+V clears the plain paste', () => {
    for (const event of [new MouseEvent('mousedown', { bubbles: true, cancelable: true }), new FocusEvent('blur')]) {
      const { editor, session } = fixture('AB')
      select(editor, 2)
      editor.view.dom.dispatchEvent(shortcut())
      editor.view.dom.dispatchEvent(event)
      select(editor, 2)
      paste(editor, 'x\ny', blocks)
      expect(session.snapshot().document.body, event.type).toBe('Ax\n\n== yB')
    }
  })
  it('pastes plain text when the paste mode is plain', () => {
    const { editor, session } = fixture('AB', prose('AB'), { pasteMode: () => 'plain' })
    select(editor, 2)
    paste(editor, 'x\ny', blocks)
    expect(session.snapshot().document.body).toBe('Ax\n\nyB')
  })
  it('pastes formatted text when the paste mode is formatted', () => {
    const { editor, session } = fixture('AB', prose('AB'), { pasteMode: () => 'formatted' })
    select(editor, 2)
    paste(editor, 'x\ny', blocks)
    expect(session.snapshot().document.body).toBe('Ax\n\n== yB')
  })
  it('does nothing for files alone without a file handler or an empty clipboard, and reports a paste over the limit', () => {
    const { editor, session, rejected } = fixture('AB')
    select(editor, 2)
    expect(paste(editor, '', '', true).defaultPrevented).toBe(true)
    expect(paste(editor, '  \n ').defaultPrevented).toBe(true)
    expect(session.snapshot().document.body).toBe('AB')
    expect(rejected).not.toHaveBeenCalled()
    paste(editor, 'x'.repeat(1048577))
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'limit' }))
    expect(session.snapshot().document.body).toBe('AB')
  })
  it('a paste of control characters only does nothing', () => {
    const { editor, session, rejected } = fixture('AB')
    select(editor, 2)
    expect(paste(editor, '\u0001\u0002').defaultPrevented).toBe(true)
    expect(session.snapshot().document.body).toBe('AB')
    expect(rejected).not.toHaveBeenCalled()
  })
  it('pastes text when files come with it', () => {
    const { editor, session } = fixture('AB')
    select(editor, 2)
    paste(editor, 'x', '', true)
    expect(session.snapshot().document.body).toBe('AxB')
  })
  it('drops a paste on a locally built block without a message', () => {
    const { editor, session, rejected } = fixture('AB')
    select(editor, 2)
    paste(editor, 'x\ny')
    const body = session.snapshot().document.body
    paste(editor, 'z\nw')
    expect(session.snapshot().document.body).toBe(body)
    expect(rejected).not.toHaveBeenCalled()
  })
})

describe('native composition boundary', () => {
  it('retains the native buffer and defers parser replies until one final source commit', async () => {
    vi.useFakeTimers()
    const { editor, session, bridge, parse } = fixture('a')
    select(editor, 2)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    expect(bridge.composing).toBe(true)
    type(editor, 'に')
    expect(session.snapshot().document.body).toBe('a')
    expect(editor.getText()).toBe('aに')
    const selection = editor.state.selection
    parse(prose('a'))
    expect(editor.getText()).toBe('aに')
    expect(editor.state.selection.eq(selection)).toBe(true)
    select(editor, 2, 3); type(editor, '日本')
    let settled = false; void bridge.settled().then(() => { settled = true })
    expect(settled).toBe(false)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { data: '日本', bubbles: true }))
    expect(session.snapshot().document.body).toBe('a')
    await vi.advanceTimersByTimeAsync(100)
    expect(session.snapshot().document.body).toBe('a日本')
    expect(session.snapshot().revision).toBe(1)
    expect(settled).toBe(true)
    expect(bridge.composing).toBe(false)
    expect(bridge.undo()).toBe(true)
    expect(session.snapshot().document.body).toBe('a')
  })
  it('defers an external source update until composition ends and writes the composition after it', async () => {
    vi.useFakeTimers()
    const { editor, session, bridge, parse, rejected } = fixture('a')
    select(editor, 2)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    type(editor, 'に')
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(0, 1), expected: 'a', insert: 'b' }],
      selection: { anchor: 0, head: 1, affinity: 'after' }, historyGroup: 'external' })
    expect(parse(prose('b', 1))).toBe(false)
    expect(editor.getText()).toBe('aに')
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { data: 'に', bubbles: true }))
    await vi.advanceTimersByTimeAsync(100)
    expect(editor.getText()).toBe('bに')
    expect(session.snapshot().document.body).toBe('bに')
    expect(bridge.composing).toBe(false)
    expect(rejected).not.toHaveBeenCalled()
  })
  it('keeps a composition that ends while an outside change waits for its parse, and writes it once the parse arrives', async () => {
    vi.useFakeTimers()
    const { editor, session, parse } = fixture('a')
    select(editor, 2)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    type(editor, 'に')
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(0, 1), expected: 'a', insert: 'b' }],
      selection: { anchor: 0, head: 1, affinity: 'after' }, historyGroup: 'external' })
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { data: 'に', bubbles: true }))
    await vi.advanceTimersByTimeAsync(100)
    expect(editor.isEditable).toBe(true)
    expect(session.snapshot().document.body).toBe('b')
    expect(parse(prose('b', 1))).toBe(true)
    expect(session.snapshot().document.body).toBe('bに')
    expect(editor.getText()).toBe('bに')
  })
  it('keeps a restarted native composition buffered until its final end', async () => {
    vi.useFakeTimers()
    const { editor, session, bridge } = fixture('a')
    select(editor, 2)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    type(editor, 'に')
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { data: 'に', bubbles: true }))
    await vi.advanceTimersByTimeAsync(20)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    type(editor, 'ほ')
    await vi.advanceTimersByTimeAsync(100)
    expect(bridge.composing).toBe(true)
    expect(session.snapshot().document.body).toBe('a')
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { data: 'ほ', bubbles: true }))
    await vi.advanceTimersByTimeAsync(100)
    expect(session.snapshot().document.body).toBe('aにほ')
    expect(session.snapshot().revision).toBe(1)
  })
  it('cancels composition without a source edit or undo entry', async () => {
    vi.useFakeTimers()
    const { editor, session, bridge } = fixture('a')
    select(editor, 2)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    type(editor, 'x'); editor.view.dispatch(editor.state.tr.delete(2, 3))
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { data: '', bubbles: true }))
    await vi.advanceTimersByTimeAsync(100)
    expect(session.snapshot().document.body).toBe('a')
    expect(session.snapshot().revision).toBe(0)
    expect(bridge.undo()).toBe(false)
  })
})

describe('isolated visual document surface', () => {
  it('shows exact projected content and exposes composition settling for save and mode switches', async () => {
    vi.useFakeTimers()
    const { session } = fixture('Hello')
    const wrapper = mount(VisualDocument, { props: { session, projection: prose('Hello'), preview: { status: 'idle' }, media: testMedia }, attachTo: document.body })
    wrappers.push(wrapper); await nextTick(); await nextTick()
    const textbox = wrapper.get('[role="textbox"]')
    expect(textbox.attributes('aria-label')).toBe('Document body')
    expect(textbox.attributes('aria-multiline')).toBe('true')
    expect(textbox.text()).toBe('Hello')
    await textbox.trigger('compositionstart')
    expect(wrapper.vm.composing).toBe(true)
    let settled = false; void wrapper.vm.settled().then(() => { settled = true })
    expect(settled).toBe(false)
    await textbox.trigger('compositionend')
    await vi.advanceTimersByTimeAsync(100)
    expect(settled).toBe(true)
    expect(wrapper.vm.composing).toBe(false)
  })
  it('reports the style of the block holding the caret as it moves', async () => {
    const { body, projection } = projectionFixture('heading-and-paragraph')
    const { session } = fixture(body, projection)
    const styles: string[] = []
    const wrapper = mount(VisualDocument, { props: { session, projection, preview: { status: 'idle' }, media: testMedia, onBlockStyle: (style: string) => styles.push(style) }, attachTo: document.body })
    wrappers.push(wrapper); await nextTick(); await nextTick()
    const editor = (wrapper.get('[role="textbox"]').element as HTMLElement & { editor: Editor }).editor
    select(editor, 2)
    expect(styles.at(-1)).toBe('h1')
    select(editor, editor.state.doc.content.size - 1)
    expect(styles.at(-1)).toBe('paragraph')
    select(editor, 3)
    expect(styles.at(-1)).toBe('h1')
  })
  it('waits for composition before attaching a replacement source session', async () => {
    vi.useFakeTimers()
    const first = fixture('first'), second = fixture('second')
    const wrapper = mount(VisualDocument, { props: { session: first.session, projection: prose('first'), preview: { status: 'idle' }, media: testMedia }, attachTo: document.body })
    wrappers.push(wrapper); await nextTick(); await nextTick()
    const textbox = wrapper.get('[role="textbox"]')
    await textbox.trigger('compositionstart')
    await wrapper.setProps({ session: second.session, projection: prose('second') })
    expect(textbox.text()).toBe('first')
    expect(wrapper.vm.composing).toBe(true)
    await textbox.trigger('compositionend')
    await vi.advanceTimersByTimeAsync(100); await nextTick()
    expect(wrapper.get('[role="textbox"]').text()).toBe('second')
    expect(first.session.snapshot().document.body).toBe('first')
  })
  it('reports no selected picture once it is unmounted', async () => {
    const { body, projection } = projectionFixture('media-edit-remove')
    const { session } = fixture(body, projection)
    const reported: unknown[] = []
    const wrapper = mount(VisualDocument, { props: { session, projection, preview: { status: 'idle' }, media: testMedia, onMediaSelection: (value: unknown) => reported.push(value) }, attachTo: document.body })
    await nextTick(); await nextTick()
    await wrapper.get('figure.visual-media').trigger('mousedown', { button: 0 }); await nextTick()
    expect(reported.at(-1)).toMatchObject({ state: { name: 'x.jpg' } })
    wrapper.unmount()
    expect(reported.at(-1)).toBeUndefined()
    expect(reported.length).toBeGreaterThan(1)
  })
  it('keeps a source-only fallback accessible without fabricating editable content', async () => {
    const body = '#custom(9)', projection: Projection = { ...prose(body), mode: 'source', nodes: [] }
    const { session } = fixture(body, projection)
    const wrapper = mount(VisualDocument, { props: { session, projection, preview: { status: 'idle' }, media: testMedia }, attachTo: document.body })
    wrappers.push(wrapper); await nextTick(); await nextTick()
    expect(wrapper.get('[role="textbox"]').attributes('contenteditable')).toBe('false')
    await wrapper.get('button').trigger('click')
    expect(wrapper.emitted('requestSource')).toEqual([[range(0, 10)]])
    expect(session.snapshot().document.body).toBe(body)
  })
  it('makes opaque source keyboard-accessible and leaves whole-document preview rendering outside', async () => {
    const body = '#custom(9)', projection: Projection = { ...prose(body), nodes: [{ kind: 'opaque', range: range(0, 10), reason: 'unsupported_syntax' }] }
    const { session } = fixture(body, projection)
    const wrapper = mount(VisualDocument, { props: { session, projection, preview: { status: 'current', revision: 0, dependencyKey: 'preview', lastGood: { revision: 0, dependencyKey: 'preview', html: '<p>Compiler output</p>' } }, media: testMedia }, attachTo: document.body })
    wrappers.push(wrapper); await nextTick(); await nextTick()
    const button = wrapper.get('button')
    expect(button.text()).toBe('Edit source')
    expect(button.attributes('type')).toBe('button')
    await button.trigger('click')
    expect(wrapper.emitted('requestSource')).toEqual([[range(0, 10)]])
    expect(wrapper.text()).not.toContain('Compiler output')
    expect(session.snapshot().document.body).toBe(body)
  })
})
