import { onMounted, onBeforeUnmount, ref, type Ref, type ComputedRef } from 'vue'

interface UseEditorKeybindingsOptions {
  isEditing: ComputedRef<boolean>
  isDirty: ComputedRef<boolean>
  postStatus: ComputedRef<string>
  showPreview: Ref<boolean>
  showSidebar: Ref<boolean>
  activePanel: Ref<string | null>
  layoutEditMode: Ref<boolean>
  showMediaPicker: Ref<boolean>
  diffMode?: Ref<boolean>
  focusMode: Ref<null | 'editor' | 'preview'>
  saveDraft: () => void
  updatePublished: () => void
  toggleLayoutMode: () => void
  exitDiffMode?: () => void
}

export function useEditorKeybindings(opts: UseEditorKeybindingsOptions) {
  const _diffMode = opts.diffMode ?? ref(false)
  const _exitDiffMode = opts.exitDiffMode ?? (() => {})

  function handleKeydown(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey

    if (mod && !e.shiftKey && e.key === 's') {
      e.preventDefault()
      if (opts.isEditing.value && !opts.isDirty.value) return
      if (opts.postStatus.value === 'draft') opts.saveDraft()
      else opts.updatePublished()
      return
    }

    if (mod && e.shiftKey && e.key.toLowerCase() === 'p') {
      e.preventDefault()
      opts.showPreview.value = !opts.showPreview.value
      return
    }

    if (mod && e.shiftKey && e.key.toLowerCase() === 'h') {
      e.preventDefault()
      if (opts.isEditing.value) opts.showSidebar.value = !opts.showSidebar.value
      return
    }

    if (mod && !e.shiftKey && e.key.toLowerCase() === 'm') {
      e.preventDefault()
      opts.showMediaPicker.value = !opts.showMediaPicker.value
      return
    }

    if (mod && e.shiftKey && e.key.toLowerCase() === 'l') {
      e.preventDefault()
      opts.toggleLayoutMode()
      return
    }

    if (e.key === 'Escape') {
      if (opts.layoutEditMode.value) {
        opts.layoutEditMode.value = false
        opts.activePanel.value = opts.activePanel.value === 'layout' ? null : opts.activePanel.value
        return
      }
      if (opts.focusMode.value) { opts.focusMode.value = null; return }
      if (opts.showMediaPicker.value) { opts.showMediaPicker.value = false; return }
      if (_diffMode.value) { _exitDiffMode(); return }
      if (opts.showPreview.value) { opts.showPreview.value = false; return }
      if (opts.showSidebar.value) { opts.showSidebar.value = false; return }
    }
  }

  onMounted(() => window.addEventListener('keydown', handleKeydown))
  onBeforeUnmount(() => window.removeEventListener('keydown', handleKeydown))
}
