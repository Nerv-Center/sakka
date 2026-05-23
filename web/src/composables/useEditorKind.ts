import { computed } from 'vue'
import { useEditorState } from './useEditorState'

export type EditorKind = 'blog' | 'notes' | 'wiki'

export function useEditorKind() {
  const { selectedSpace, allSpaces } = useEditorState()

  const kind = computed<EditorKind>(() => {
    const slug = selectedSpace.value
    if (!slug) return 'blog'
    const space = allSpaces.value.find(s => s.slug === slug)
    const t = space?.space_type ?? 'blog'
    if (t === 'notes' || t === 'wiki') return t
    return 'blog'
  })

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
