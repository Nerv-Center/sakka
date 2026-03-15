import { ref, type Ref } from 'vue'
import { uploadMedia } from '@/api/client'
import { classifyMedia } from '@/utils/mediaTypes'
import type { EditorView } from '@codemirror/view'

export function useMediaDragDrop(
  editorView: Ref<EditorView | null>,
  selectedSpace: Ref<string>,
  onUploaded?: () => void,
  onTypImport?: (content: string) => void,
) {
  const draggingFile = ref(false)
  let dragCounter = 0

  function onEditorDragEnter(e: DragEvent) {
    e.preventDefault()
    if (!e.dataTransfer?.types.includes('Files')) return
    dragCounter++
    draggingFile.value = true
  }

  function onEditorDragLeave(e: DragEvent) {
    e.preventDefault()
    dragCounter--
    if (dragCounter <= 0) {
      dragCounter = 0
      draggingFile.value = false
    }
  }

  function onEditorDragOver(e: DragEvent) {
    e.preventDefault()
  }

  async function onEditorDrop(e: DragEvent) {
    e.preventDefault()
    dragCounter = 0
    draggingFile.value = false

    const files = e.dataTransfer?.files
    if (!files?.length || !editorView.value) return

    // Intercept .typ files — read as text instead of uploading
    const typFile = Array.from(files).find(f => f.name.endsWith('.typ'))
    if (typFile && onTypImport) {
      const text = await typFile.text()
      onTypImport(text)
      return
    }

    const pos = editorView.value.posAtCoords({ x: e.clientX, y: e.clientY })
    const insertAt = pos ?? editorView.value.state.selection.main.from

    try {
      const entries = await uploadMedia(files, selectedSpace.value || undefined)
      const snippets = entries.map(entry => {
        const cat = classifyMedia(entry.name)
        if (cat === 'image' || cat === 'video') return `#media("${entry.url}")`
        return `#link("${entry.url}")[${entry.name}]`
      })
      const text = snippets.join('\n')
      editorView.value.dispatch({
        changes: { from: insertAt, insert: text },
        selection: { anchor: insertAt + text.length },
      })
      editorView.value.focus()
      onUploaded?.()
    } catch { /* upload errors handled by the API layer */ }
  }

  return {
    draggingFile,
    onEditorDragEnter,
    onEditorDragLeave,
    onEditorDragOver,
    onEditorDrop,
  }
}
