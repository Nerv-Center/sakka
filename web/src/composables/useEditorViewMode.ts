import { ref, computed, type Ref, type ShallowRef } from 'vue'
import type { EditorView } from '@codemirror/view'
import { parseMediaCall, replaceMediaOnLine, type MediaParams } from '@/editor/mediaParams'

type PreviewMode = 'browse' | 'pan' | 'block'
type FocusMode = null | 'editor' | 'preview'

interface UseEditorViewModeOptions {
  showPreview: Ref<boolean>
  diffMode: Ref<boolean>
  editorView: ShallowRef<EditorView | null>
}

export function useEditorViewMode(opts: UseEditorViewModeOptions) {
  // --- Preview layout ---
  const previewLayout = ref<'split' | 'tab'>(
    (localStorage.getItem('sakka-editor-preview-layout') as 'split' | 'tab') || 'split',
  )
  const previewTabActive = ref<'editor' | 'preview'>('editor')

  // --- Focus mode ---
  const focusMode = ref<FocusMode>(null)

  function enterFocus(mode: 'editor' | 'preview') {
    focusMode.value = mode
  }
  function exitFocus() {
    focusMode.value = null
  }

  // --- Preview mode ---
  const previewMode = ref<PreviewMode>('browse')

  function cyclePreviewMode() {
    const modes: PreviewMode[] = ['browse', 'pan', 'block']
    const idx = modes.indexOf(previewMode.value)
    previewMode.value = modes[(idx + 1) % modes.length] ?? 'browse'
  }

  function setPreviewMode(m: PreviewMode) {
    if (previewMode.value === m) previewMode.value = 'browse'
    else previewMode.value = m
    if (previewMode.value !== 'block') closeImageEditor()
  }

  // --- Computed visibility ---
  const previewVisible = computed(() => {
    if (focusMode.value === 'preview') return true
    if (!opts.showPreview.value || opts.diffMode.value) return false
    if (previewLayout.value === 'tab') return previewTabActive.value === 'preview'
    return true // split mode
  })

  const previewIsFullWidth = computed(() =>
    focusMode.value === 'preview' || previewLayout.value === 'tab',
  )

  // --- Image editor ---
  const editingImage = ref<{
    line: number
    params: MediaParams
    top?: number
    left?: number
  } | null>(null)

  const imageEditorIsDocked = computed(() =>
    !focusMode.value && previewLayout.value === 'split',
  )

  function handleImageClick(line: number) {
    const view = opts.editorView.value
    if (!view || !Number.isInteger(line) || line < 1 || line > view.state.doc.lines) return

    const docLine = view.state.doc.line(line)
    const params = parseMediaCall(docLine.text)
    if (!params) return

    editingImage.value = { line, params }
  }

  function handleImageUpdate(params: MediaParams) {
    if (!editingImage.value || !opts.editorView.value) return

    const line = editingImage.value.line
    if (line > opts.editorView.value.state.doc.lines) {
      closeImageEditor()
      return
    }
    const docLine = opts.editorView.value.state.doc.line(line)
    const newText = replaceMediaOnLine(docLine.text, params)

    opts.editorView.value.dispatch({
      changes: { from: docLine.from, to: docLine.to, insert: newText },
    })

    editingImage.value = { ...editingImage.value, params: parseMediaCall(newText) ?? params }
  }

  function closeImageEditor() {
    editingImage.value = null
  }

  return {
    // Preview layout
    previewLayout,
    previewTabActive,
    // Focus mode
    focusMode,
    enterFocus,
    exitFocus,
    // Preview mode
    previewMode,
    cyclePreviewMode,
    setPreviewMode,
    // Computed
    previewVisible,
    previewIsFullWidth,
    // Image editor
    editingImage,
    imageEditorIsDocked,
    handleImageClick,
    handleImageUpdate,
    closeImageEditor,
  }
}
