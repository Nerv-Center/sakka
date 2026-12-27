import { ref, type Ref } from 'vue'
import { uploadMedia } from '@/api/media'
import { PartialUploadError } from '@/api/media-upload'
import type { MediaEntry } from '@/api/types'
import { classifyMedia } from '@/utils/mediaTypes'
import { mediaAddress } from '@/utils/mediaPath'
import { mediaSnippet } from '@/composables/useEditorMedia'
import type { EditorView } from '@codemirror/view'

/**
 * Drops files into the code editor: a `.typ` file is read as text, any other files are uploaded and their snippets
 * inserted at the drop point. A failed upload goes to `onUploadError`, and the files known to be stored before it are
 * inserted. `onUploaded` runs after every upload attempt, since a failed one can have stored files too.
 */
export function useMediaDragDrop(
  editorView: Ref<EditorView | null>,
  selectedSpace: Ref<string>,
  onUploaded?: () => void,
  onTypImport?: (content: string) => void,
  onUploadError?: (error: unknown) => void,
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

  function insertEntries(entries: MediaEntry[], insertAt: number) {
    if (!editorView.value) return
    const snippets = entries.map(entry => {
      const cat = classifyMedia(entry.name)
      if (cat === 'image' || cat === 'video') return mediaSnippet(mediaAddress(entry.name))
      return `#link("${mediaAddress(entry.name)}")[${entry.name}]`
    })
    const text = snippets.join('\n')
    editorView.value.dispatch({
      changes: { from: insertAt, insert: text },
      selection: { anchor: insertAt + text.length },
    })
    editorView.value.focus()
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
      insertEntries(await uploadMedia(files, selectedSpace.value || undefined), insertAt)
    } catch (error) {
      onUploadError?.(error)
      if (error instanceof PartialUploadError) insertEntries(error.entries, insertAt)
    }
    onUploaded?.()
  }

  return {
    draggingFile,
    onEditorDragEnter,
    onEditorDragLeave,
    onEditorDragOver,
    onEditorDrop,
  }
}
