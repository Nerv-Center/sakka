import { ref, computed, watch, type Ref } from 'vue'
import { useRouter } from 'vue-router'
import { createPost } from '@/api/client'
import { useSpaceNotesCache } from './useSpaceNotesCache'
import { useEditorKind } from './useEditorKind'
import { makeWikilinkSource } from '@/editor/wikilinkAutocomplete'
import { noteRoute } from '@/utils/note-paths'
import { resolveJump } from '@/utils/note-jump'
import { STORAGE_KEYS } from '@/utils/storage-keys'
import type { CompletionSource } from '@codemirror/autocomplete'
import type { SlugInfo } from '@/editor/resolveWikilinksFrontend'

export interface UseNotesEditorOptions {
  selectedSpace: Ref<string>
  selectedCategory: Ref<string>
}

export function useNotesEditor(opts: UseNotesEditorOptions) {
  const router = useRouter()
  const { isNotesMode, isWikiMode } = useEditorKind()

  // ── Cache + slug map ──────────────────────────────────────────────────────
  const notesCache = useSpaceNotesCache(opts.selectedSpace)

  // Refresh when space changes (immediate covers initial mount)
  watch(opts.selectedSpace, (s) => { if (s) notesCache.refresh() }, { immediate: true })

  /**
   * O(1) slug → info map derived from notesCache. Passed to PreviewPane so it
   * can resolve [[wikilink]] placeholder anchors emitted by the Typst compiler.
   * Uses the same cache singleton — no extra fetches.
   */
  const slugInfoMap = computed<Map<string, SlugInfo>>(() => {
    const m = new Map<string, SlugInfo>()
    for (const n of notesCache.notes.value) {
      m.set(n.slug, { slug: n.slug, title: n.title, category_slug: n.category_slug })
    }
    return m
  })

  // ── Inline new-note creation (from autocomplete) ─────────────────────────
  /** Inline create-new-note flow triggered from autocomplete's "Create new note" row. */
  async function createNewNoteInline(query: string): Promise<{ slug: string } | null> {
    if (!isNotesMode.value || !opts.selectedSpace.value || !opts.selectedCategory.value) return null
    try {
      const result = await createPost(opts.selectedSpace.value, opts.selectedCategory.value, {
        slug: query,
        title: query,
        body: '',
        draft: false,
      })
      notesCache.refresh(true)
      return { slug: result.slug }
    } catch (e) {
      console.error('[notes] inline create failed:', e)
      return null
    }
  }

  // ── Wikilink autocomplete source ─────────────────────────────────────────
  /** CompletionSource ref — null when not in notes/wiki mode so the compartment installs []. */
  const wikilinkSource = computed<CompletionSource | null>(() => {
    if (!isNotesMode.value && !isWikiMode.value) return null
    return makeWikilinkSource({
      getNotes: () => notesCache.notes.value,
      onCreateNew: createNewNoteInline,
    })
  })

  // ── Cmd/Ctrl+click handler ───────────────────────────────────────────────
  /** Cmd/Ctrl+click handler ref — null when not in notes/wiki mode. */
  const onWikilinkJump = computed<((slug: string) => void) | null>(() => {
    if (!isNotesMode.value && !isWikiMode.value) return null
    return (slug: string) => {
      const path = resolveJump(opts.selectedSpace.value, slug, slugInfoMap.value)
      if (path) router.push(path)
    }
  })

  // ── Tag click + navigator search ─────────────────────────────────────────
  /**
   * Seed string pushed from NoteHead tag-clicks to NavigatorPanel's search
   * input. NavigatorPanel treats this as a one-way "initial query" — the user
   * can continue typing freely after it is applied.
   */
  const navigatorSearch = ref<string>('')

  function onNavigateToTag(tag: string) {
    navigatorSearch.value = `#${tag}`
    // Open the navigator so the filtered results are immediately visible
    navigatorOpen.value = true
  }

  function onMetaRailNavigate(slug: string, categorySlug?: string) {
    if (categorySlug) {
      router.push(noteRoute(opts.selectedSpace.value, categorySlug, slug))
      return
    }
    const path = resolveJump(opts.selectedSpace.value, slug, slugInfoMap.value)
    if (path) router.push(path)
  }

  // ── Note head timestamp ──────────────────────────────────────────────────
  const postModified = ref<number | null>(null)
  // Notes-mode last-edited timestamp (epoch seconds from post.modified). null for new notes.
  const noteUpdatedAt = computed<string | null>(() => {
    const m = postModified.value
    return m ? new Date(m * 1000).toISOString() : null
  })

  // ── Navigator open state ─────────────────────────────────────────────────
  // Navigator open/close state (notes mode only).
  // Defaults to open; persisted to localStorage so it survives navigation.
  const navigatorOpen = ref<boolean>(
    localStorage.getItem(STORAGE_KEYS.NAVIGATOR_OPEN) !== '0'
  )
  watch(navigatorOpen, (v) => {
    localStorage.setItem(STORAGE_KEYS.NAVIGATOR_OPEN, v ? '1' : '0')
  })

  // ── Public API ───────────────────────────────────────────────────────────
  return {
    // Cache
    notesCache,
    slugInfoMap,
    // Autocomplete + click-through
    wikilinkSource,
    onWikilinkJump,
    createNewNoteInline,
    // Navigation handlers
    onNavigateToTag,
    onMetaRailNavigate,
    // Head data
    postModified,
    noteUpdatedAt,
    // Navigator state
    navigatorOpen,
    navigatorSearch,
  }
}
