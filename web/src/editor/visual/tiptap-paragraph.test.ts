import { afterEach, describe, expect, it, vi } from 'vitest'
import { Editor } from '@tiptap/core'
import { TextSelection } from '@tiptap/pm/state'
import { attachVisualEditor } from './tiptap-adapter'
import { visualExtensions } from './tiptap-presentation'
import { testLabels, testMedia } from './test-labels'
import { createSourceSession } from './source-session'
import { documentFixture } from '../../composables/visual-post/test-fixtures'
import type { EditableNode, InlineMark, Projection } from './types'

const range = (from: number, to: number) => ({ from, to })
const bytes = (text: string) => new TextEncoder().encode(text).length
const live: (() => void)[] = []
const capabilities = ['replace', 'paragraph', 'break', 'inlineMark', 'link'] as const
function fixture(body: string, block: EditableNode, suffix = '') {
  const session = createSourceSession(documentFixture(body + suffix))
  let projection: Projection = { revision: 0, mode: 'visual', byteLength: bytes(body + suffix), diagnostics: [], nodes: [block,
    ...(suffix ? [{ kind: 'opaque' as const, range: range(bytes(body), bytes(body + suffix)), reason: 'unsupported_syntax' }] : [])] }
  const element = document.body.appendChild(document.createElement('div'))
  const editor = new Editor({ element, extensions: visualExtensions({ labels: testLabels, media: testMedia }), content: '', injectCSS: false, enableInputRules: false, enablePasteRules: false })
  const rejected = vi.fn(), bridge = attachVisualEditor(editor, session, () => projection, { onRejected: rejected })
  live.push(() => { bridge.destroy(); editor.destroy(); element.remove() })
  return { editor, session, bridge, rejected, parse(next: Projection) { projection = next; return bridge.updateProjection() } }
}
function literal(body: string, text = body, from = 0): EditableNode {
  return { kind: 'editable', range: range(0, bytes(body)), text, ...(from ? { contentRange: range(from, bytes(body)) } : {}) }
}
function marked(open: string, text: string, close: string, kind: InlineMark['kind'] = 'strong') {
  const body = open + text + close, contentRange = range(bytes(open), bytes(open + text))
  const node: EditableNode = { kind: 'editable', range: range(0, bytes(body)), text, children: [{ kind: 'text', range: contentRange, text,
    maps: [{ kind: 'identity', range: contentRange, display: range(0, text.length) }],
    marks: [{ kind, range: range(0, bytes(body)), contentRange, ...(kind === 'link' ? { href: 'https://example.test' } : {}) }] }] }
  return { body, node }
}
function role(body: string, text: string, prefix: string, kind: 'heading' | 'listItem' | 'quote'): EditableNode {
  const contentRange = range(bytes(prefix), bytes(prefix + text))
  return { ...literal(body, text), role: kind, contentRange,
    ...(kind === 'quote' ? {} : { prefixRange: range(0, bytes(prefix)) }),
    ...(kind === 'heading' ? { level: 1 } : { capabilities: [...capabilities] }),
    ...(kind === 'listItem' ? { ordered: prefix !== '- ', ...(prefix === '7. ' ? { number: 7 } : {}) } : {}) }
}
function select(editor: Editor, from: number, to = from) { editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, from, to))) }
function enter(editor: Editor) { editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })) }
function type(editor: Editor, value: string) { editor.view.dispatch(editor.state.tr.insertText(value)) }
afterEach(() => { for (const destroy of live.splice(0)) destroy() })

describe('Enter at proved structural boundaries', () => {
  it.each([
    ['= ab', 'ab', '= ', 'heading', 3, '= ab\n\n', 'heading', 'paragraph'],
    ['- ab', 'ab', '- ', 'listItem', 5, '- ab\n- ', 'bulletList', 'bulletList'],
    ['+ ab', 'ab', '+ ', 'listItem', 5, '+ ab\n+ ', 'orderedList', 'orderedList'],
    ['7. ab', 'ab', '7. ', 'listItem', 5, '7. ab\n8. ', 'orderedList', 'orderedList'],
    ['#quote[ab]', 'ab', '#quote[', 'quote', 4, '#quote[ab]\n\n', 'blockquote', 'paragraph'],
  ] as const)('continues writing after %s with a delayed parser', (body, text, prefix, kind, at, expected, first, second) => {
    const f = fixture(body, role(body, text, prefix, kind))
    select(f.editor, at); enter(f.editor)
    expect(f.session.snapshot().document.body).toBe(expected)
    expect(f.editor.state.doc.child(0).type.name).toBe(first)
    expect(f.editor.state.doc.child(1).type.name).toBe(second)
    type(f.editor, '#😀')
    expect(f.session.snapshot().document.body).toBe(expected + '\\#😀')
    expect(f.editor.isEditable).toBe(true)
    expect(f.rejected).not.toHaveBeenCalled()
    expect(f.bridge.undo()).toBe(true)
    expect(f.session.snapshot().document.body).toBe(expected)
    expect(f.bridge.undo()).toBe(true)
    expect(f.session.snapshot().document.body).toBe(body)
    expect(f.bridge.redo()).toBe(true)
    expect(f.bridge.redo()).toBe(true)
    expect(f.session.snapshot().document.body).toBe(expected + '\\#😀')
    type(f.editor, '!')
    expect(f.session.snapshot().document.body).toBe(expected + '\\#😀!')
  })
  it.each([
    ['*', '*', 'strong'], ['_', '_', 'emphasis'], ['`', '`', 'code'], ['#link("https://example.test")[', ']', 'link'],
  ] as const)('closes %s at the end and starts unformatted prose', (open, close, kind) => {
    const m = marked(open, 'ab', close, kind), f = fixture(m.body, m.node)
    select(f.editor, 3); enter(f.editor); type(f.editor, '#')
    expect(f.session.snapshot().document.body).toBe(m.body + '\n\n\\#')
    expect(f.editor.state.doc.child(1).firstChild?.marks).toEqual([])
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it.each([
    ['*', '*', 'strong'], ['_', '_', 'emphasis'], ['`', '`', 'code'], ['#link("https://example.test")[', ']', 'link'],
  ] as const)('splits and reopens %s in the middle using exact wrapper bytes', (open, close, kind) => {
    const m = marked(open, 'a😀b', close, kind), f = fixture(m.body, m.node, '\r\n\r\n#custom[保留]')
    select(f.editor, 2); enter(f.editor); type(f.editor, 'X')
    expect(f.session.snapshot().document.body).toBe(open + 'a' + close + '\r\n\r\n' + open + 'X😀b' + close + '\r\n\r\n#custom[保留]')
    expect(f.editor.state.doc.child(0).textContent).toBe('a')
    expect(f.editor.state.doc.child(1).textContent).toBe('X😀b')
    expect(f.editor.state.doc.child(2).type.name).toBe('sourceOpaque')
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('splits a quote in the middle without moving the second half out of its exact call wrapper', () => {
    const body = '#quote([a😀b])', f = fixture(body, role(body, 'a😀b', '#quote([', 'quote'))
    select(f.editor, 3); enter(f.editor); type(f.editor, 'X')
    expect(f.session.snapshot().document.body).toBe('#quote([a])\n\n#quote([X😀b])')
    expect(f.editor.state.doc.child(1).type.name).toBe('blockquote')
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('exits an empty list item into a paragraph immediately after creating it', () => {
    const f = fixture('- a', role('- a', 'a', '- ', 'listItem'))
    select(f.editor, 4); enter(f.editor); enter(f.editor); type(f.editor, 'after')
    expect(f.session.snapshot().document.body).toBe('- a\n\nafter')
    expect(f.editor.state.doc.child(1).type.name).toBe('paragraph')
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('accepts Enter after safe literal typing while the parser still has the previous revision', () => {
    const m = marked('*', 'ab', '*'), f = fixture(m.body, m.node)
    select(f.editor, 3); type(f.editor, '😀'); enter(f.editor); type(f.editor, 'after')
    expect(f.session.snapshot().document.body).toBe('*ab😀*\n\nafter')
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('keeps an empty continued list caret when its authoritative parse arrives', () => {
    const f = fixture('- a', role('- a', 'a', '- ', 'listItem'))
    select(f.editor, 4); enter(f.editor)
    const selected = f.editor.state.selection
    expect(f.parse({ revision: 1, mode: 'visual', byteLength: 6, diagnostics: [], nodes: [
      role('- a', 'a', '- ', 'listItem'),
      { kind: 'editable', range: range(3, 4), text: ' ', children: [{ kind: 'text', range: range(3, 4), text: ' ', marks: [], maps: [{ kind: 'space', range: range(3, 4), display: range(0, 1) }] }] },
      { kind: 'editable', range: range(4, 6), text: '', role: 'listItem', ordered: false, contentRange: range(6, 6), prefixRange: range(4, 6), capabilities: [...capabilities] },
    ] })).toBe(true)
    expect(f.editor.state.selection.eq(selected)).toBe(true)
    expect(f.bridge.selection()?.head).toBe(6)
    type(f.editor, 'b')
    expect(f.session.snapshot().document.body).toBe('- a\n- b')
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('splits nested marks and updates the same mark on neighboring runs', () => {
    const strong: InlineMark = { kind: 'strong', range: range(0, 10), contentRange: range(1, 9) }
    const emphasis: InlineMark = { kind: 'emphasis', range: range(3, 7), contentRange: range(4, 6) }
    const run = (from: number, to: number, text: string, marks: InlineMark[]) => ({ kind: 'text' as const, range: range(from, to), text, marks, maps: [{ kind: 'identity' as const, range: range(from, to), display: range(0, text.length) }] })
    const f = fixture('*a _bc_ d*', { ...literal('*a _bc_ d*', 'a bc d'), children: [run(1, 3, 'a ', [strong]), run(4, 6, 'bc', [strong, emphasis]), run(7, 9, ' d', [strong])] })
    select(f.editor, 4); enter(f.editor); type(f.editor, 'X')
    expect(f.session.snapshot().document.body).toBe('*a _b_*\n\n*_Xc_ d*')
    expect(f.editor.state.doc.child(0).textContent).toBe('a b')
    expect(f.editor.state.doc.child(1).textContent).toBe('Xc d')
    select(f.editor, f.editor.state.doc.content.size - 1); type(f.editor, '!')
    expect(f.session.snapshot().document.body).toBe('*a _b_*\n\n*_Xc_ d!*')
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('splits a heading in the middle and keeps the remainder as ordinary prose', () => {
    const f = fixture('= a😀b', role('= a😀b', 'a😀b', '= ', 'heading'))
    select(f.editor, 2); enter(f.editor); type(f.editor, 'X')
    expect(f.session.snapshot().document.body).toBe('= a\n\nX😀b')
    expect(f.editor.state.doc.child(1).type.name).toBe('paragraph')
  })
  it('splits a list item in the middle and preserves the later literal content', () => {
    const f = fixture('- a😀b', role('- a😀b', 'a😀b', '- ', 'listItem'))
    select(f.editor, 4); enter(f.editor); type(f.editor, 'X')
    expect(f.session.snapshot().document.body).toBe('- a\n- X😀b')
    expect(f.editor.state.doc.child(1).type.name).toBe('bulletList')
  })
  it('removes selected marked content without leaving empty delimiters', () => {
    const m = marked('*', 'ab', '*'), f = fixture(m.body, m.node)
    select(f.editor, 1, 3); enter(f.editor); type(f.editor, 'X')
    expect(f.session.snapshot().document.body).toBe('\n\nX')
    expect(f.editor.state.doc.child(1).firstChild?.marks).toEqual([])
  })
  it('retains unsafe inline islands and declines a structural edit through their unproved scope', () => {
    const f = fixture('a #custom()', { ...literal('a #custom()', 'a ￼'), capabilities: ['replace'], children: [
      { kind: 'text', range: range(0, 2), text: 'a ', maps: [{ kind: 'identity', range: range(0, 2), display: range(0, 2) }], marks: [] },
      { kind: 'opaque', range: range(2, 11), reason: 'unsupported_syntax' },
    ] })
    select(f.editor, 2); enter(f.editor)
    expect(f.session.snapshot().document.body).toBe('a #custom()')
    expect(f.rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
  })

  it('uses a native caret move that precedes the browser selectionchange event', () => {
    const m = marked('*', 'ab', '*'), f = fixture(m.body, m.node)
    f.editor.view.focus()
    select(f.editor, 1)
    const text = f.editor.view.dom.querySelector('strong')!.firstChild!
    const delayed = (event: Event) => event.stopImmediatePropagation()
    document.addEventListener('selectionchange', delayed, true)
    try { window.getSelection()!.setBaseAndExtent(text, 2, text, 2); enter(f.editor) }
    finally { document.removeEventListener('selectionchange', delayed, true) }
    expect(f.session.snapshot().document.body).toBe('*ab*\n\n')
    expect(f.bridge.selection()?.head).toBe(6)
  })

  it('continues a zero-padded numeric list marker without changing its existing spelling', () => {
    const node = { ...role('007. ab', 'ab', '007. ', 'listItem'), number: 7 }
    const f = fixture('007. ab', node)
    select(f.editor, 5); enter(f.editor); type(f.editor, 'next')
    expect(f.session.snapshot().document.body).toBe('007. ab\n008. next')
  })

})
