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

  return {
    kind,
    isBlogMode: computed(() => kind.value === 'blog'),
    isNotesMode: computed(() => kind.value === 'notes'),
    isWikiMode: computed(() => kind.value === 'wiki'),
  }
}
