import { afterEach, describe, expect, it, vi } from 'vitest'
import { Editor } from '@tiptap/core'
import { NodeSelection, TextSelection } from '@tiptap/pm/state'
import { attachVisualEditor } from './tiptap-adapter'
import { visualExtensions } from './tiptap-presentation'
import { testLabels, testMedia } from './test-labels'
import { createSourceSession } from './source-session'
import { projectionFixture } from './test-projections'
import type { DocumentDraft } from './document-types'

const live: (() => void)[] = []
afterEach(() => { for (const destroy of live.splice(0)) destroy(); vi.useRealTimers() })

/** An editor over a real parser projection from the shared fixture file. */
function fixture(name: string) {
  const { body, projection } = projectionFixture(name)
  const document: DocumentDraft = { body, frontmatter: { raw: 'unknown = 1\n', bodySeparator: '\n\n' }, tableSources: [],
    metadata: { title: 'Title', tags: [], summary: '', byline: '', draft: true, date: '', publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
  const session = createSourceSession(document)
  const element = globalThis.document.body.appendChild(globalThis.document.createElement('div'))
  const editor = new Editor({ element, extensions: visualExtensions({ labels: testLabels, media: testMedia }), content: '', injectCSS: false, enableInputRules: false, enablePasteRules: false })
  const rejected = vi.fn(), bridge = attachVisualEditor(editor, session, () => projection, { onRejected: rejected })
  live.push(() => { bridge.destroy(); editor.destroy(); element.remove() })
  return { editor, session, bridge, rejected, body: () => session.snapshot().document.body }
}
function select(editor: Editor, from: number, to = from) { editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, from, to))) }
function key(editor: Editor, name: string) { editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true })) }
function type(editor: Editor, value: string) { editor.view.dispatch(editor.state.tr.insertText(value)) }
const texts = (editor: Editor) => { const result: string[] = []; editor.state.doc.forEach(node => result.push(node.textContent)); return result }

describe('edits across blocks in the writing view', () => {
  it('Backspace at the start of a paragraph joins it to the one above', () => {
    const f = fixture('two-paragraphs')
    select(f.editor, 8); key(f.editor, 'Backspace')
    expect(f.body()).toBe('FirstSecond')
    expect(texts(f.editor)).toEqual(['FirstSecond'])
    expect(f.editor.state.selection.head).toBe(6)
    expect(f.rejected).not.toHaveBeenCalled()
    type(f.editor, 'X')
    expect(f.body()).toBe('FirstXSecond')
    expect(f.bridge.undo()).toBe(true)
    expect(f.bridge.undo()).toBe(true)
    expect(f.body()).toBe('First\n\nSecond')
    expect(texts(f.editor)).toEqual(['First', 'Second'])
  })
  it('Delete at the end of a paragraph joins the next one', () => {
    const f = fixture('heading-and-paragraph')
    select(f.editor, 6); key(f.editor, 'Delete')
    expect(f.body()).toBe('= Titlebody')
    expect(f.editor.state.doc.childCount).toBe(1)
    expect(f.editor.state.doc.child(0).type.name).toBe('heading')
    expect(f.editor.state.doc.child(0).textContent).toBe('Titlebody')
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('Backspace after a Typst block selects it, then removes it', () => {
    const f = fixture('typst-block-between-paragraphs')
    select(f.editor, 5); key(f.editor, 'Backspace')
    expect(f.editor.state.selection).toBeInstanceOf(NodeSelection)
    expect(f.editor.state.selection.from).toBe(3)
    expect(f.body()).toBe('a\n\n#custom[x]\n\nb')
    key(f.editor, 'Backspace')
    expect(f.body()).toBe('a\n\nb')
    expect(texts(f.editor)).toEqual(['a', 'b'])
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('Backspace at the start of the document changes nothing', () => {
    const f = fixture('two-paragraphs'), before = f.editor.state.doc
    select(f.editor, 1); key(f.editor, 'Backspace')
    select(f.editor, 14); key(f.editor, 'Delete')
    expect(f.body()).toBe('First\n\nSecond')
    expect(f.editor.state.doc.eq(before)).toBe(true)
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('typing over a selection across paragraphs replaces it', () => {
    const f = fixture('three-paragraphs')
    select(f.editor, 2, 13); type(f.editor, 'X')
    expect(f.body()).toBe('OXree')
    expect(texts(f.editor)).toEqual(['OXree'])
    expect(f.editor.state.selection.head).toBe(3)
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('typing uses a selection the browser has not reported yet', () => {
    const f = fixture('three-paragraphs')
    f.editor.view.focus(); select(f.editor, 2)
    const paragraphs = f.editor.view.dom.querySelectorAll('p')
    const delayed = (event: Event) => event.stopImmediatePropagation()
    document.addEventListener('selectionchange', delayed, true)
    try {
      window.getSelection()!.setBaseAndExtent(paragraphs[0]!.firstChild!, 1, paragraphs[2]!.firstChild!, 2)
      const press = new KeyboardEvent('keypress', { key: 'X', bubbles: true, cancelable: true })
      Object.defineProperty(press, 'charCode', { value: 88 })
      f.editor.view.dom.dispatchEvent(press)
    } finally { document.removeEventListener('selectionchange', delayed, true) }
    expect(f.body()).toBe('OXree')
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('cut across paragraphs removes the selection', () => {
    const f = fixture('three-paragraphs')
    select(f.editor, 2, 13)
    f.editor.view.dispatch(f.editor.state.tr.deleteSelection().setMeta('uiEvent', 'cut'))
    expect(f.body()).toBe('Oree')
    expect(texts(f.editor)).toEqual(['Oree'])
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('typing over a selection that starts in bold keeps the bold delimiters', () => {
    const f = fixture('bold-in-two-paragraphs')
    // "a *bold* x" / "y *more* z": from after "bo" to before "re".
    select(f.editor, 5, 15); type(f.editor, 'Q')
    expect(f.body()).toBe('a *boQ**re* z')
    expect(f.rejected).not.toHaveBeenCalled()
  })
  it('a join next to a comment is refused and reported', () => {
    const f = fixture('comment-before-separator'), before = f.editor.state.doc
    select(f.editor, 9); key(f.editor, 'Backspace')
    expect(f.rejected).toHaveBeenCalledWith(expect.objectContaining({ code: 'unsupported_edit' }))
    expect(f.body()).toBe('First // note\n\nSecond')
    expect(f.editor.state.doc.eq(before)).toBe(true)
  })
  it('a join on a block that is still being parsed changes nothing and reports nothing', () => {
    const f = fixture('two-paragraphs')
    // Typing marks "Second" as built locally until the parser returns its structure.
    select(f.editor, 14); type(f.editor, 'X')
    expect(f.body()).toBe('First\n\nSecondX')
    const before = f.editor.state.doc
    select(f.editor, 8); key(f.editor, 'Backspace')
    expect(f.rejected).not.toHaveBeenCalled()
    expect(f.body()).toBe('First\n\nSecondX')
    expect(f.editor.state.doc.eq(before)).toBe(true)
  })
  it('composition over a selection across paragraphs deletes the selection first', async () => {
    vi.useFakeTimers()
    const f = fixture('three-paragraphs')
    select(f.editor, 2, 13)
    f.editor.view.dom.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }))
    expect(f.body()).toBe('Oree')
    type(f.editor, 'に')
    f.editor.view.dom.dispatchEvent(new CompositionEvent('compositionend', { data: 'に', bubbles: true }))
    await vi.advanceTimersByTimeAsync(100)
    expect(f.body()).toBe('Oにree')
    expect(f.rejected).not.toHaveBeenCalled()
  })
})
