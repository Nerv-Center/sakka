import { computed } from 'vue'
import { editorKindOf } from '@/utils/editor-kind'
import { useEditorState } from './useEditorState'

export function useEditorKind() {
  const { selectedSpace, allSpaces } = useEditorState()

  const kind = computed(() => editorKindOf(selectedSpace.value, allSpaces.value))

  const isBlogMode = computed(() => kind.value === 'blog')

  return {
    kind,
    isBlogMode,
    isNotesMode: computed(() => kind.value === 'notes'),
    isWikiMode: computed(() => kind.value === 'wiki'),
    // Convenience for the common "always-live" predicate: notes ∪ wiki. UI
    // sites that hide publish chrome, run fast autosave, and surface the
    // navigator/meta-rail are all driven by this single concept. Adding
    // a new always-live kind later (encrypted notes, etc.) only needs the
    // `kind` computed updated — call sites stay correct.
    isLiveMode: computed(() => !isBlogMode.value),
  }
}
