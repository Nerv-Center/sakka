// Setup shared by the writing view adapter tests.
import { vi } from 'vitest'
import { Editor } from '@tiptap/core'
import { TextSelection } from '@tiptap/pm/state'
import { attachVisualEditor, type VisualEditorOptions } from './tiptap-adapter'
import { visualExtensions } from './tiptap-presentation'
import { testLabels, testMedia } from './test-labels'
import { createSourceSession } from './source-session'
import type { DocumentDraft } from './document-types'
import type { Projection } from './types'

const live: { editor: Editor; destroy(): void }[] = []
export const bytes = (text: string) => new TextEncoder().encode(text).length
export const range = (from: number, to: number) => ({ from, to })
export function prose(text: string, revision = 0): Projection {
  return { revision, mode: 'visual', byteLength: bytes(text), nodes: [{ kind: 'editable', range: range(0, bytes(text)), text }], diagnostics: [] }
}
export function fixture(body = 'Hello', initial = prose(body), options: VisualEditorOptions = {}) {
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
/** Destroys every editor `fixture` built; call it after each test. */
export function destroyFixtures() { for (const item of live.splice(0)) item.destroy(); vi.useRealTimers() }
export function type(editor: Editor, text: string) { editor.view.dispatch(editor.state.tr.insertText(text)) }
export function select(editor: Editor, from: number, to = from) { editor.view.dispatch(editor.state.tr.setSelection(TextSelection.create(editor.state.doc, from, to))) }
export function key(editor: Editor, name: string, shiftKey = false) { editor.view.dom.dispatchEvent(new KeyboardEvent('keydown', { key: name, shiftKey, bubbles: true, cancelable: true })) }
