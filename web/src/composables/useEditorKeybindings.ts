import { onMounted, onBeforeUnmount, ref, type Ref, type ComputedRef } from 'vue'
import { isModalDialogOpen } from '@/utils/modal-dialog'

interface UseEditorKeybindingsOptions {
  isEditing: ComputedRef<boolean>
  isDirty: ComputedRef<boolean>
  postStatus: ComputedRef<string>
  showPreview: Ref<boolean>
  focusMode: Ref<null | 'editor' | 'preview'>
  saveDraft: () => void
  updatePublished: () => void
  diffMode?: Ref<boolean>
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

    // An open modal dialog closes on this Escape; the editor stays as it is.
    if (e.key === 'Escape' && !isModalDialogOpen()) {
      if (opts.focusMode.value) { opts.focusMode.value = null; return }
      if (_diffMode.value) { _exitDiffMode(); return }
      if (opts.showPreview.value) { opts.showPreview.value = false; return }
    }
  }

  onMounted(() => window.addEventListener('keydown', handleKeydown))
  onBeforeUnmount(() => window.removeEventListener('keydown', handleKeydown))
}
