import { afterEach, describe, expect, it, vi } from 'vitest'
import { Editor } from '@tiptap/core'
import { config, mount, type VueWrapper } from '@vue/test-utils'
import { nextTick } from 'vue'
import VisualDocument from '../../components/editor/VisualDocument.vue'
import { NodeSelection, TextSelection } from '@tiptap/pm/state'
import { attachVisualEditor, type VisualEditorOptions } from './tiptap-adapter'
import { modKey } from './shortcut-keys'
import { visualExtensions } from './tiptap-presentation'
import { testLabels, testMedia } from './test-labels'
import { projectionFixture } from './test-projections'
import { createSourceSession } from './source-session'
import type { DocumentDraft, RawSelection } from './document-types'
import type { EditableNode, Projection, ProjectionNode } from './types'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
config.global.plugins = [createI18n({ legacy: false, locale: 'en', messages: { en } })]
const wrappers: VueWrapper[] = []
const live: { editor: Editor; destroy(): void }[] = []
const bytes = (text: string) => new TextEncoder().encode(text).length
const range = (from: number, to: number) => ({ from, to })
function prose(text: string, revision = 0): Projection {
  return { revision, mode: 'visual', byteLength: bytes(text), nodes: [{ kind: 'editable', range: range(0, bytes(text)), text }], diagnostics: [] }
}
function fixture(body = 'Hello', initial = prose(body), options: VisualEditorOptions = {}) {
  const doc: DocumentDraft = { body, frontmatter: { raw: 'unknown = 1\r\n', bodySeparator: '\r\n\r\n' }, metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
    visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null }, tableSources: [] }
  const session = createSourceSession(doc)
  let projection = initial
  const editor = new Editor({ element: document.body.appendChild(document.createElement('div')), extensions: visualExtensions({ labels: testLabels, media: testMedia }), content: '', injectCSS: false, enableInputRules: false, enablePasteRules: false })
  const rejected = vi.fn(), bridge = attachVisualEditor(editor, session, () => projection, { ...options, onRejected: rejected })
  const destroy = () => { const element = editor.options.element as HTMLElement; bridge.destroy(); editor.destroy(); element.remove() }
  live.push({ editor, destroy })
  return { editor, session, bridge, rejected, parse(next: Projection) { projection = next; return bridge.updateProjection() } }
}
afterEach(() => { for (const wrapper of wrappers.splice(0)) wrapper.unmount(); for (const item of live.splice(0)) item.destroy(); vi.useRealTimers() })
function type(editor: Editor, text: string) { editor.view.dispatch(editor.state.tr.insertText(text)) }
function select(editor: Editor, from: number, to = from) { editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, from, to))) }
function key(editor: Editor, name: string, shiftKey = false) { editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: name, shiftKey, bubbles: true, cancelable: true })) }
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
    expect(bridge.run({ kind: 'heading', level: 1 })).toBe(false)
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
  it('rejects collapsed formatting without leaving uncommitted stored marks', () => {
    const { editor, session, rejected } = fixture('a')
    select(editor, 2)
    editor.commands.toggleBold()
    expect(editor.state.storedMarks?.map(mark => mark.type.name) ?? []).toEqual([])
    expect(rejected).toHaveBeenCalled()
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
  it('Bold with a collapsed caret reports the refusal', () => {
    const { editor, session, rejected } = fixture('one two')
    select(editor, 2, 2); ctrl(editor, 'b')
    expect(session.snapshot().document.body).toBe('one two')
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ kind: 'rejected', code: 'unsupported_edit' }))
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
  it('drops a mark edit on a locally built block without a message', () => {
    const { editor, session, bridge, rejected } = fixture('one two')
    select(editor, 1, 4)
    expect(bridge.run({ kind: 'inlineMark', mark: 'strong', action: 'toggle' })).toBe(true)
    expect(bridge.run({ kind: 'inlineMark', mark: 'strong', action: 'toggle' })).toBe(false)
    expect(session.snapshot().document.body).toBe('*one* two')
    expect(rejected).not.toHaveBeenCalled()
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
  it('does nothing for files alone or an empty clipboard, and reports a paste over the limit', () => {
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
  it('defers an external source update until composition ends and rejects its stale buffer', async () => {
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
    expect(editor.getText()).toBe('b')
    expect(session.snapshot().document.body).toBe('b')
    expect(bridge.composing).toBe(false)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'stale_revision' }))
  })
  it('discards a stale composition buffer while awaiting the new source projection', async () => {
    vi.useFakeTimers()
    const { editor, session, parse } = fixture('a')
    select(editor, 2)
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    type(editor, 'に')
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(0, 1), expected: 'a', insert: 'b' }],
      selection: { anchor: 0, head: 1, affinity: 'after' }, historyGroup: 'external' })
    editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { data: 'に', bubbles: true }))
    await vi.advanceTimersByTimeAsync(100)
    expect(editor.getText()).toBe('a')
    expect(editor.isEditable).toBe(false)
    expect(session.snapshot().document.body).toBe('b')
    expect(parse(prose('b', 1))).toBe(true)
    expect(editor.getText()).toBe('b')
    expect(editor.isEditable).toBe(true)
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

describe('media insert at the caret', () => {
  /** The parse of a body of blank-line-separated blocks: the import is opaque, `#media("…")` an image block, anything else a paragraph. */
  function parsedBlocks(body: string, revision: number): Projection {
    const nodes: ProjectionNode[] = []
    let from = 0
    for (const part of body.split('\n\n')) {
      const at = range(from, from + bytes(part)), media = /^#media\("([^"]*)"\)$/.exec(part)
      if (!part) { from = at.to + 2; continue }
      if (part.startsWith('#import')) nodes.push({ kind: 'opaque', range: at, reason: 'import' })
      else if (media) nodes.push({ kind: 'editable', range: at, text: '', role: 'media', media: { call: 'media', kind: 'image', source: { value: media[1]!, valueRange: range(from + 7, at.to - 1) }, arguments: [], appendAt: at.to - 1 } })
      else nodes.push({ kind: 'editable', range: at, text: part })
      from = at.to + 2
    }
    return { revision, mode: 'visual', byteLength: bytes(body), nodes, diagnostics: [] }
  }
  const caretAt = (at: number): RawSelection => ({ anchor: at, head: at, affinity: 'after' })
  function insertCat(body: string, at: number) {
    const fixed = fixture(body)
    select(fixed.editor, at + 1)
    expect(fixed.bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    expect(fixed.rejected).not.toHaveBeenCalled()
    const inserted = fixed.session.snapshot().document.body
    expect(fixed.parse(parsedBlocks(inserted, fixed.session.snapshot().revision))).toBe(true)
    expect(fixed.editor.view.dom.querySelector('figure.visual-media')).not.toBeNull()
    return { ...fixed, inserted }
  }
  it('puts the caret where the text after the picture starts once the parse arrives', () => {
    const { bridge, inserted } = insertCat('Text more', 5)
    expect(inserted).toContain('#import "sakka.typ": media')
    expect(inserted).toContain('#media("cat.png")')
    expect(bridge.selection()).toEqual(caretAt(bytes(inserted.slice(0, inserted.indexOf('more')))))
  })
  it('selects a picture inserted at the end of the body', () => {
    const { editor, inserted } = insertCat('Text', 4)
    expect(inserted).toBe('#import "sakka.typ": media\n\nText\n\n#media("cat.png")\n\n')
    const selected = editor.state.selection
    expect(selected).toBeInstanceOf(NodeSelection)
    expect((selected as NodeSelection).node.type.name).toBe('sourceMedia')
  })
  it('gives the same caret after undo and redo of the insert', () => {
    const { editor, session, bridge, parse, inserted } = insertCat('Text more', 5)
    const after = bridge.selection()
    expect(session.undo()).toBeTruthy()
    parse(prose('Text more', session.snapshot().revision))
    expect(session.redo()).toBeTruthy()
    expect(session.snapshot().document.body).toBe(inserted)
    parse(parsedBlocks(inserted, session.snapshot().revision))
    expect(bridge.selection()).toEqual(after)
    expect(editor.view.dom.querySelector('figure.visual-media')).not.toBeNull()
  })
  it('gives the focus back once the parse arrives', () => {
    const { editor, session, parse } = fixture('Hello')
    editor.view.focus()
    expect(editor.view.hasFocus()).toBe(true)
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }], selection: caretAt(5), historyGroup: 'external' })
    expect(editor.isEditable).toBe(false)
    // A browser drops the focus of an element that stops being editable; jsdom does not.
    ;(editor.view.dom as HTMLElement).blur()
    expect(editor.view.hasFocus()).toBe(false)
    expect(parse(prose('Hello!', 1))).toBe(true)
    expect(editor.isEditable).toBe(true)
    expect(editor.view.hasFocus()).toBe(true)
  })
  it('leaves the focus in a field the writer moved to during the wait', () => {
    const { editor, session, parse } = fixture('Hello')
    const field = document.body.appendChild(document.createElement('input'))
    try {
      editor.view.focus()
      session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }], selection: caretAt(5), historyGroup: 'external' })
      field.focus()
      expect(parse(prose('Hello!', 1))).toBe(true)
      expect(document.activeElement).toBe(field)
    } finally { field.remove() }
  })
  it('reports a refused insert and leaves the body unchanged', () => {
    const { body, projection } = projectionFixture('media-insert-renamed-module')
    const { session, bridge, rejected } = fixture(body, projection)
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(false)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
    expect(session.snapshot().document.body).toBe(body)
  })
})

describe('caret and focus after a change that waits for the parse', () => {
  const IMPORT = '#import "sakka.typ": media\n\n'
  const caretAt = (at: number): RawSelection => ({ anchor: at, head: at, affinity: 'after' })
  const opaque = (from: number, to: number): ProjectionNode => ({ kind: 'opaque', range: range(from, to), reason: 'unsupported_syntax' })
  const paragraph = (from: number, to: number, text: string): EditableNode => ({ kind: 'editable', range: range(from, to), text })
  const picture = (from: number, to: number, name: string): ProjectionNode => ({ kind: 'editable', range: range(from, to), text: '', role: 'media', contentRange: range(to, to), capabilities: [],
    media: { call: 'media', kind: 'image', source: { value: name, valueRange: range(from + 7, to - 1) }, arguments: [], appendAt: to - 1 } })
  const heading = (shift: number): EditableNode => ({ kind: 'editable', range: range(shift, shift + 7), text: 'Title', role: 'heading', level: 1, children: [
    { kind: 'text', range: range(shift + 2, shift + 7), text: 'Title', marks: [], maps: [{ kind: 'identity', range: range(shift + 2, shift + 7), display: range(0, 5) }] }] })
  /** The parser's projection of `body`, given as its exact node list. */
  function parsed(body: string, revision: number, nodes: ProjectionNode[]): Projection {
    return { revision, mode: 'visual', byteLength: bytes(body), nodes, diagnostics: [],
      ...(body.startsWith(IMPORT) ? { sakkaImport: { range: range(0, 26), itemsEnd: 26, names: ['media'], wildcard: false } } : {}) }
  }
  /** `Text` with `cat.png` inserted at its end and the parser's projection of the result installed. */
  function catAfterText() {
    const fixed = fixture('Text')
    select(fixed.editor, 5)
    expect(fixed.bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    const body = fixed.session.snapshot().document.body
    expect(body).toBe(`${IMPORT}Text\n\n#media("cat.png")\n\n`)
    expect(fixed.parse(parsed(body, fixed.session.snapshot().revision, [opaque(0, 28), paragraph(28, 32, 'Text'), opaque(32, 34), picture(34, 51, 'cat.png'), opaque(51, 53), paragraph(53, 53, '')]))).toBe(true)
    return fixed
  }
  function blockAt(editor: Editor, type: string): number {
    let at = -1
    editor.state.doc.forEach((node, offset) => { if (node.type.name === type) at = offset })
    return at
  }

  it('keeps writing below a picture inserted at the end of the body', () => {
    const { editor, session } = catAfterText()
    const selected = editor.state.selection
    expect(selected).toBeInstanceOf(TextSelection)
    expect(selected.empty).toBe(true)
    expect(selected.$head.parent.type.name).toBe('paragraph')
    expect(selected.$head.parent.textContent).toBe('')
    type(editor, 'x')
    expect(session.snapshot().document.body).toBe(`${IMPORT}Text\n\n#media("cat.png")\n\nx`)
  })
  it('keeps the writing view editable after a picture inserted into an empty body', () => {
    const { editor, session, bridge, parse } = fixture('')
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    const body = session.snapshot().document.body
    expect(body).toBe(`${IMPORT}#media("cat.png")\n\n`)
    expect(parse(parsed(body, session.snapshot().revision, [opaque(0, 28), picture(28, 45, 'cat.png'), opaque(45, 47), paragraph(47, 47, '')]))).toBe(true)
    expect(editor.isEditable).toBe(true)
    type(editor, 'x')
    expect(session.snapshot().document.body).toBe(`${IMPORT}#media("cat.png")\n\nx`)
  })
  it('inserts after a selected picture', () => {
    const { editor, session, bridge, rejected } = catAfterText()
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, blockAt(editor, 'sourceMedia'))))
    expect(bridge.insertMedia({ call: 'media', name: 'dog.png' })).toBe(true)
    expect(rejected).not.toHaveBeenCalled()
    expect(session.snapshot().document.body).toMatch(/#media\("cat\.png"\)\s+#media\("dog\.png"\)/)
  })
  it('inserts after a selected Typst block', () => {
    const { body, projection } = projectionFixture('typst-block-between-paragraphs')
    const { editor, session, bridge, rejected } = fixture(body, projection)
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, blockAt(editor, 'sourceOpaque'))))
    expect(bridge.insertMedia({ call: 'media', name: 'cat.png' })).toBe(true)
    expect(rejected).not.toHaveBeenCalled()
    expect(session.snapshot().document.body).toBe(`${IMPORT}a\n\n#custom[x]\n\n#media("cat.png")\n\nb`)
  })
  it('puts a caret inside a heading marker at the start of the heading text', () => {
    const body = 'Intro\n\n= Title\n\nHello'
    const { editor, session, parse } = fixture(body, { revision: 0, mode: 'visual', byteLength: bytes(body), nodes: [paragraph(0, 5, 'Intro'), heading(7), paragraph(16, 21, 'Hello')], diagnostics: [] })
    // An outside edit turns "Intro" into "Intro!" and leaves the caret between "=" and the space.
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }], selection: caretAt(9), selectionAfter: caretAt(9), historyGroup: 'external' })
    const next = session.snapshot().document.body
    expect(parse({ revision: 1, mode: 'visual', byteLength: bytes(next), nodes: [paragraph(0, 6, 'Intro!'), heading(8), paragraph(17, 22, 'Hello')], diagnostics: [] })).toBe(true)
    const $head = editor.state.selection.$head
    expect($head.parent.textContent).toBe('Title')
    expect($head.parentOffset).toBe(0)
  })
  it('leaves the caret alone when a change does not touch the body', () => {
    const body = '= Title\n\nHello'
    const { editor, session } = fixture(body, { revision: 0, mode: 'visual', byteLength: bytes(body), nodes: [heading(0), paragraph(9, 14, 'Hello')], diagnostics: [] })
    const inHello = editor.state.doc.child(0).nodeSize + 4
    select(editor, inHello)
    expect(session.transact({ baseRevision: 0, origin: 'metadata', edits: [], envelope: { metadata: { title: 'New' } }, selection: caretAt(0), historyGroup: 'metadata:title' } as never).kind).toBe('applied')
    expect(editor.state.selection.head).toBe(inHello)
  })
  it('drops the focus record when the parse leaves editing off', () => {
    const { editor, session, parse } = fixture('Hello')
    editor.view.focus()
    session.transact({ baseRevision: 0, origin: 'source', edits: [{ range: range(5, 5), expected: '', insert: '!' }], selection: caretAt(5), historyGroup: 'external' })
    // A browser drops the focus of an element that stops being editable; jsdom does not.
    ;(editor.view.dom as HTMLElement).blur()
    expect(parse({ revision: 1, mode: 'source', byteLength: 6, nodes: [], diagnostics: [] })).toBe(true)
    expect(editor.isEditable).toBe(false)
    expect(parse(prose('Hello!', 1))).toBe(true)
    expect(editor.isEditable).toBe(true)
    expect(editor.view.hasFocus()).toBe(false)
  })
})

describe('selected media blocks', () => {
  function selectMedia(editor: Editor) {
    let at = -1
    editor.state.doc.forEach((node, offset) => { if (node.type.name === 'sourceMedia') at = offset })
    editor.view.dispatch(editor.state.tr.setSelection(NodeSelection.create(editor.state.doc, at)))
    return at
  }
  const mediaBlock = (projection: Projection) => projection.nodes.findIndex(node => node.kind === 'editable' && node.role === 'media')
  it('restores a raw block range as a selected media block', () => {
    const { body, projection } = projectionFixture('media-edit-bare')
    const node = projection.nodes[mediaBlock(projection)]!
    for (const [anchor, head] of [[node.range.from, node.range.to], [node.range.to, node.range.from]]) {
      const { editor, bridge } = fixture(body, projection)
      expect(bridge.restoreSelection({ anchor: anchor!, head: head!, affinity: 'after' })).toBe(true)
      expect(editor.state.selection).toBeInstanceOf(NodeSelection)
      expect((editor.state.selection as NodeSelection).node.type.name).toBe('sourceMedia')
    }
  })
  it('keeps the picture selected after a width change once the parse arrives', () => {
    // Text after the picture: without the block rule the caret would fall into it.
    const { body, projection } = projectionFixture('media-edit-text-after')
    const { editor, session, bridge, parse, rejected } = fixture(body, projection)
    const at = selectMedia(editor)
    expect(bridge.changeMedia(mediaBlock(projection), { name: 'width', percent: 50 })).toBe(true)
    expect(rejected).not.toHaveBeenCalled()
    const changed = projectionFixture('media-edit-text-after-width')
    expect(session.snapshot().document.body).toBe(changed.body)
    expect(parse({ ...changed.projection, revision: session.snapshot().revision })).toBe(true)
    const selected = editor.state.selection
    expect(selected).toBeInstanceOf(NodeSelection)
    expect(selected.from).toBe(at)
    expect((selected as NodeSelection).node.attrs.widthPercent).toBe(50)
    expect(session.undo()?.document.body).toBe(body)
  })
  it('is current at once, and again only when the parse of a change arrives', async () => {
    const { body, projection } = projectionFixture('media-edit-text-after')
    const { session, bridge, parse } = fixture(body, projection)
    let caughtUp = false
    await bridge.current()
    expect(bridge.changeMedia(mediaBlock(projection), { name: 'width', percent: 50 })).toBe(true)
    void bridge.current().then(() => { caughtUp = true })
    await Promise.resolve()
    expect(caughtUp).toBe(false)
    expect(parse({ ...projectionFixture('media-edit-text-after-width').projection, revision: session.snapshot().revision })).toBe(true)
    await Promise.resolve()
    expect(caughtUp).toBe(true)
  })
  it('releases a wait for the view when it is destroyed', async () => {
    const { body, projection } = projectionFixture('media-edit-text-after')
    const { bridge } = fixture(body, projection)
    expect(bridge.changeMedia(mediaBlock(projection), { name: 'width', percent: 50 })).toBe(true)
    const waiting = bridge.current()
    bridge.destroy()
    await expect(waiting).resolves.toBeUndefined()
  })
  it('reads the controls of a picture from the installed view', () => {
    const { body, projection } = projectionFixture('media-edit-controls')
    const { bridge } = fixture(body, projection)
    expect(bridge.mediaState(mediaBlock(projection))).toEqual({ name: 'cat.png', align: 'center', fit: 'contain', widthPercent: 34, scaling: 'pixelated', alt: 'A cat', caption: 'On the mat' })
    expect(bridge.mediaState(0)).toBeUndefined()
    const youtube = projectionFixture('media-youtube')
    expect(fixture(youtube.body, youtube.projection).bridge.mediaState(mediaBlock(youtube.projection))).toBeUndefined()
  })
  it('reports a refused change and leaves the body unchanged', () => {
    const { body, projection } = projectionFixture('media-youtube')
    const { session, bridge, rejected } = fixture(body, projection)
    expect(bridge.changeMedia(mediaBlock(projection), { name: 'width', percent: 50 })).toBe(false)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
    expect(session.snapshot().document.body).toBe(body)
  })
  it('removes a picture as one undo step', () => {
    const { body, projection } = projectionFixture('media-edit-remove')
    const { session, bridge } = fixture(body, projection)
    expect(bridge.removeMedia(mediaBlock(projection))).toBe(true)
    expect(session.snapshot().document.body).toBe('#import "sakka.typ": media\n\na\n\nb')
    expect(session.undo()?.document.body).toBe(body)
  })
  it('Backspace on a selected YouTube block removes it', () => {
    const { body, projection } = projectionFixture('media-youtube-after-text')
    const { editor, session } = fixture(body, projection)
    selectMedia(editor)
    const event = new KeyboardEvent('keydown', { key: 'Backspace', bubbles: true, cancelable: true })
    editor.view.dom.dispatchEvent(event)
    expect(event.defaultPrevented).toBe(true)
    expect(session.snapshot().document.body).toBe('#import "sakka.typ": youtube\n\nText')
  })
  it('Delete on a selected picture removes it', () => {
    const { body, projection } = projectionFixture('media-edit-remove')
    const { editor, session } = fixture(body, projection)
    selectMedia(editor); key(editor, 'Delete')
    expect(session.snapshot().document.body).toBe('#import "sakka.typ": media\n\na\n\nb')
  })
  it('Backspace on a picture between a list item and an indented line leaves both as written', () => {
    const { body, projection } = projectionFixture('media-edit-remove-indent')
    const { editor, session, rejected } = fixture(body, projection)
    selectMedia(editor); key(editor, 'Backspace')
    expect(session.snapshot().document.body).toBe(body)
    expect(rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
  })
})
