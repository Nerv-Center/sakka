import { computed, ref } from 'vue'
import { useBreakpoint } from '@/composables/useBreakpoint'
import { STORAGE_KEYS } from '@/utils/storage-keys'

/** Narrow editors use a full-width pane without changing the desktop preference. */
export function useEditorPreviewLayout() {
  const isCompactEditor = useBreakpoint('(max-width: 699px)')
  const readPreference = () => localStorage.getItem(STORAGE_KEYS.EDITOR_PREVIEW_LAYOUT) === 'tab' ? 'tab' : 'split'
  const preferredLayout = ref(readPreference())
  const previewLayout = computed(() => isCompactEditor.value ? 'tab' : preferredLayout.value)
  function syncPreviewLayout() { preferredLayout.value = readPreference() }
  return { isCompactEditor, previewLayout, syncPreviewLayout }
}
