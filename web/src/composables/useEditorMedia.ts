import { ref, type Ref, type ShallowRef } from 'vue'
import type { EditorView } from '@codemirror/view'
import { ensureSakkaImport as ensureSakkaImportUtil } from '@/editor/ensureImport'
import { mediaFilename } from '@/utils/mediaPath'
import { listMedia } from '@/api/client'
import type { MediaEntry } from '@/api/types'

interface UseEditorMediaOptions {
  editorView: ShallowRef<EditorView | null>
}

export function useEditorMedia(opts: UseEditorMediaOptions) {
  const showMediaPicker = ref(false)
  const allMedia = ref<MediaEntry[]>([])
  const mediaLoading = ref(false)

  function insertSnippet(snippet: string) {
    const view = opts.editorView.value
    if (!view) return
    const { from, to } = view.state.selection.main
    view.dispatch({
      changes: { from, to, insert: snippet },
      selection: { anchor: from + snippet.length },
    })
    view.focus()
  }

  function ensureSakkaImport(symbol: string) {
    if (!opts.editorView.value) return
    ensureSakkaImportUtil(opts.editorView.value, symbol)
  }

  function handleMediaSelect(url: string) {
    ensureSakkaImport('media')
    insertSnippet(`#media("${mediaFilename(url)}")`)
    showMediaPicker.value = false
  }

  function handleMediaInsert(url: string) {
    ensureSakkaImport('media')
    insertSnippet(`#media("${mediaFilename(url)}")`)
  }

  function handleMediaFind(media: MediaEntry) {
    const view = opts.editorView.value
    if (!view) return
    const doc = view.state.doc.toString()
    const urlIdx = doc.indexOf(media.url)
    const idx = urlIdx !== -1 ? urlIdx : doc.indexOf(media.name)
    if (idx === -1) return
    const len = urlIdx !== -1 ? media.url.length : media.name.length
    view.dispatch({
      selection: { anchor: idx, head: idx + len },
      scrollIntoView: true,
    })
    view.focus()
  }

  function handleMediaChanged() {
    listMedia().then(m => { allMedia.value = m }).catch((e) => { console.warn('Failed to refresh media list:', e) })
  }

  async function loadMediaPanel() {
    mediaLoading.value = true
    try {
      allMedia.value = await listMedia()
    } catch { /* ignore */ }
    mediaLoading.value = false
  }

  return {
    showMediaPicker, allMedia, mediaLoading,
    insertSnippet, handleMediaSelect, handleMediaInsert,
    handleMediaFind, handleMediaChanged, loadMediaPanel,
  }
}
