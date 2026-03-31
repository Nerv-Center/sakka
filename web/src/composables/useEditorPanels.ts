import { ref, computed, watch, type Ref, type ShallowRef } from 'vue'
import type { EditorView } from '@codemirror/view'
import { getPostHistory } from '@/api/client'
import type { VersionEntry } from '@/api/types'
import { ensureSakkaImport } from '@/editor/ensureImport'

type FocusMode = null | 'editor' | 'preview'

interface UseEditorPanelsOptions {
  editorView: ShallowRef<EditorView | null>
  focusMode: Ref<FocusMode>
  selectedSpace: Ref<string>
  selectedCategory: Ref<string>
  slug: Ref<string>
  body: Ref<string>
  historyEntries: Ref<VersionEntry[]>
}

export function useEditorPanels(opts: UseEditorPanelsOptions) {
  // --- Sidebar ---
  const showSidebar = ref(localStorage.getItem('sakka-editor-sidebar') === '1')
  const sidebarModeRef = ref<'inline' | 'floating'>(
    (localStorage.getItem('sakka-sidebar-mode') as 'inline' | 'floating') || 'inline',
  )
  const sidebarIsFloating = computed(() => !!opts.focusMode.value || sidebarModeRef.value === 'floating')

  watch(showSidebar, (on) => {
    localStorage.setItem('sakka-editor-sidebar', on ? '1' : '0')
  })

  // --- Metadata ---
  const showMetadata = ref(localStorage.getItem('sakka-editor-metadata') !== '0') // visible by default

  function toggleMetadata() {
    showMetadata.value = !showMetadata.value
    localStorage.setItem('sakka-editor-metadata', showMetadata.value ? '1' : '0')
  }

  // --- History ---
  const historyLoading = ref(false)

  async function loadHistory() {
    if (!opts.selectedSpace.value || !opts.selectedCategory.value || !opts.slug.value) return
    historyLoading.value = true
    try {
      opts.historyEntries.value = await getPostHistory(opts.selectedSpace.value, opts.selectedCategory.value, opts.slug.value)
    } catch {
      opts.historyEntries.value = []
    } finally {
      historyLoading.value = false
    }
  }

  // --- Multi-media picker ---
  const mediaPickerMode = ref<'single' | 'carousel' | 'compare'>('single')

  function openMediaPicker(
    mode: 'single' | 'carousel' | 'compare',
    showMediaPicker: Ref<boolean>,
    loadMediaPanel: () => void,
  ) {
    mediaPickerMode.value = mode
    showMediaPicker.value = true
    loadMediaPanel()
  }

  function handleMultiMediaSelect(urls: string[], options?: { fit?: string }) {
    const view = opts.editorView.value
    if (!view || urls.length < 2) return

    const filenames = urls.map(u => {
      if (u.startsWith('/media/')) return u.slice(7)
      if (u.startsWith('media/')) return u.slice(6)
      return u
    })

    let snippet: string
    if (mediaPickerMode.value === 'carousel') {
      const slides = filenames.map(f => `  media("${f}"),`).join('\n')
      const fitParam = options?.fit && options.fit !== 'cover' ? `  fit: "${options.fit}",\n` : ''
      snippet = `#carousel(\n${fitParam}${slides}\n)\n`
    } else {
      snippet = `#compare("${filenames[0]}", "${filenames[1]}")\n`
    }

    // Ensure imports
    ensureSakkaImport(view, mediaPickerMode.value === 'carousel' ? 'carousel' : 'compare')
    if (mediaPickerMode.value === 'carousel') ensureSakkaImport(view, 'media')

    // Insert before the current line
    const cursor = view.state.selection.main.head
    const line = view.state.doc.lineAt(cursor)
    const insertAt = line.from

    view.dispatch({
      changes: { from: insertAt, insert: snippet + '\n' },
      selection: { anchor: insertAt + snippet.length },
    })
    view.focus()
  }

  // --- Import .typ file ---
  function handleImportFile(content: string) {
    opts.body.value = content
    const view = opts.editorView.value
    if (view) {
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: content },
      })
    }
  }

  return {
    // Sidebar
    showSidebar,
    sidebarModeRef,
    sidebarIsFloating,
    // Metadata
    showMetadata,
    toggleMetadata,
    // History
    historyLoading,
    loadHistory,
    // Multi-media picker
    mediaPickerMode,
    openMediaPicker,
    handleMultiMediaSelect,
    // Import
    handleImportFile,
  }
}
