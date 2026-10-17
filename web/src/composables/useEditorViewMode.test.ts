import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ref, shallowRef } from 'vue'
import { EditorState, type TransactionSpec } from '@codemirror/state'
import type { EditorView } from '@codemirror/view'
import { useEditorViewMode } from './useEditorViewMode'
beforeEach(() => vi.stubGlobal('localStorage', { getItem: () => null }))
afterEach(() => vi.unstubAllGlobals())

describe('image edits after manual source changes', () => {
  it('closes the inspector when the selected line was deleted', () => {
    const view = {
      state: EditorState.create({ doc: 'Heading\n#media("photo.jpg")' }),
      dispatch(spec: TransactionSpec) { this.state = this.state.update(spec).state },
    }
    const editor = useEditorViewMode({ showPreview: ref(true), diffMode: ref(false), editorView: shallowRef(view as unknown as EditorView) })
    editor.handleImageClick(2)
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: 'Heading' } })
    expect(() => editor.handleImageUpdate({ filename: 'photo.jpg', align: 'center' })).not.toThrow()
    expect(editor.editingImage.value).toBeNull()
    expect(view.state.doc.toString()).toBe('Heading')
  })

  it('ignores a stale preview line outside the current document', () => {
    const view = { state: EditorState.create({ doc: 'Heading' }) }
    const editor = useEditorViewMode({ showPreview: ref(true), diffMode: ref(false), editorView: shallowRef(view as unknown as EditorView) })
    for (const line of [0, 2, NaN, 1.5]) {
      expect(() => editor.handleImageClick(line)).not.toThrow()
      expect(editor.editingImage.value).toBeNull()
    }
  })

  it('preserves the current source values and refreshes inspector parameters', () => {
    const view = {
      state: EditorState.create({ doc: '#media("photo.jpg", alt: "old", width: 50%)' }),
      dispatch(spec: TransactionSpec) { this.state = this.state.update(spec).state },
    }
    const editor = useEditorViewMode({ showPreview: ref(true), diffMode: ref(false), editorView: shallowRef(view as unknown as EditorView) })
    editor.handleImageClick(1)
    view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: '#media("photo.jpg", alt: "new", width: 80%)' } })
    editor.handleImageUpdate({ filename: 'photo.jpg', align: 'center' })
    expect(view.state.doc.toString()).toBe('#media("photo.jpg", alt: "new", width: 80%, align: center)')
    expect(editor.editingImage.value?.params).toEqual({ filename: 'photo.jpg', alt: 'new', width: '80%', align: 'center' })
  })
})
