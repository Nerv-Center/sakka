import { describe, it, expect, beforeEach, vi, afterEach } from 'vitest'
import { ref, nextTick } from 'vue'
import { useNotesEditor } from './useNotesEditor'
import { useEditorState } from './useEditorState'
import { __resetSpaceNotesCacheForTests } from './useSpaceNotesCache'
import type { SpaceInfo, PostLight } from '@/api/types'

// ── Mocks ────────────────────────────────────────────────────────────────────

vi.mock('@/api/client', () => ({
  createPost: vi.fn(),
  listPostsLight: vi.fn().mockResolvedValue([]),
}))

const routerPush = vi.fn()

vi.mock('vue-router', () => ({
  useRouter: () => ({ push: routerPush }),
}))

// localStorage mock (happy-dom exposes null in some configurations)
function makeLocalStorageMock(): Storage {
  const store = new Map<string, string>()
  return {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => { store.set(key, String(value)) },
    removeItem: (key: string) => { store.delete(key) },
    clear: () => { store.clear() },
    get length() { return store.size },
    key: (index: number) => [...store.keys()][index] ?? null,
  } as Storage
}

let localStorageMock: Storage

// ── Helpers ──────────────────────────────────────────────────────────────────

const state = useEditorState()

function mkSpace(slug: string, space_type: string): SpaceInfo {
  return {
    slug,
    name: slug,
    category_count: 0,
    description: null,
    theme: null,
    space_type,
    layout: null,
    cover: null,
    cover_remix_id: null,
    visibility: 'public',
    default_visibility: null,
    default_license: null,
    backend_name: null,
    git_remote: null,
  }
}

function mkNote(slug: string, title = slug, category_slug = 'notes'): PostLight {
  return { slug, title, category_slug, updated_at: 0, tags: [], parent_category: null, parent_slug: null }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

describe('useNotesEditor', () => {
  beforeEach(() => {
    localStorageMock = makeLocalStorageMock()
    vi.stubGlobal('localStorage', localStorageMock)
    state.reset()
    __resetSpaceNotesCacheForTests()
    routerPush.mockClear()
    vi.clearAllMocks()
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('formats PostInfo.modified as Unix milliseconds', () => {
    const { postModified, noteUpdatedAt } = useNotesEditor({ selectedSpace: ref(''), selectedCategory: ref('') })
    expect(noteUpdatedAt.value).toBeNull()
    postModified.value = 1791849600123
    expect(noteUpdatedAt.value).toBe('2026-10-13T00:00:00.123Z')
  })

  // ── notesCache.refresh() on space change ──────────────────────────────────

  it('calls notesCache.refresh() when selectedSpace becomes non-empty', async () => {
    const { listPostsLight } = await import('@/api/client')
    const mockList = vi.mocked(listPostsLight)
    mockList.mockResolvedValue([])

    state.allSpaces.value = [mkSpace('my-notes', 'notes')]
    const selectedSpace = ref('my-notes')
    const selectedCategory = ref('general')

    useNotesEditor({ selectedSpace, selectedCategory })
    await nextTick()

    expect(mockList).toHaveBeenCalledWith('my-notes')
  })

  it('does not call notesCache.refresh() when space is empty string', async () => {
    const { listPostsLight } = await import('@/api/client')
    const mockList = vi.mocked(listPostsLight)
    mockList.mockResolvedValue([])

    const selectedSpace = ref('')
    const selectedCategory = ref('general')

    useNotesEditor({ selectedSpace, selectedCategory })
    await nextTick()

    expect(mockList).not.toHaveBeenCalled()
  })

  it('re-calls refresh when selectedSpace changes to a new value', async () => {
    const { listPostsLight } = await import('@/api/client')
    const mockList = vi.mocked(listPostsLight)
    mockList.mockResolvedValue([])

    state.allSpaces.value = [mkSpace('a', 'notes'), mkSpace('b', 'notes')]
    const selectedSpace = ref('a')
    const selectedCategory = ref('general')

    useNotesEditor({ selectedSpace, selectedCategory })
    await nextTick()
    expect(mockList).toHaveBeenCalledWith('a')

    selectedSpace.value = 'b'
    await nextTick()
    expect(mockList).toHaveBeenCalledWith('b')
  })

  // ── slugInfoMap ───────────────────────────────────────────────────────────

  it('builds slugInfoMap correctly from cache notes', async () => {
    const { listPostsLight } = await import('@/api/client')
    const mockList = vi.mocked(listPostsLight)
    const notes = [mkNote('hello-world', 'Hello World', 'general'), mkNote('foo', 'Foo', 'other')]
    mockList.mockResolvedValue(notes)

    state.allSpaces.value = [mkSpace('n', 'notes')]
    const selectedSpace = ref('n')
    const selectedCategory = ref('general')

    const { slugInfoMap, notesCache } = useNotesEditor({ selectedSpace, selectedCategory })
    await notesCache.refresh()
    await nextTick()

    expect(slugInfoMap.value.size).toBe(2)
    expect(slugInfoMap.value.get('hello-world')).toEqual({
      slug: 'hello-world',
      title: 'Hello World',
      category_slug: 'general',
    })
    expect(slugInfoMap.value.get('foo')).toEqual({
      slug: 'foo',
      title: 'Foo',
      category_slug: 'other',
    })
  })

  // ── wikilinkSource ────────────────────────────────────────────────────────

  it('wikilinkSource is null in blog mode', () => {
    state.allSpaces.value = [mkSpace('blog', 'blog')]
    state.selectedSpace.value = 'blog'
    const selectedSpace = state.selectedSpace
    const selectedCategory = ref('general')

    const { wikilinkSource } = useNotesEditor({ selectedSpace, selectedCategory })
    expect(wikilinkSource.value).toBeNull()
  })

  it('wikilinkSource is non-null in notes mode', () => {
    state.allSpaces.value = [mkSpace('my-notes', 'notes')]
    state.selectedSpace.value = 'my-notes'
    const selectedSpace = state.selectedSpace
    const selectedCategory = ref('general')

    const { wikilinkSource } = useNotesEditor({ selectedSpace, selectedCategory })
    expect(wikilinkSource.value).not.toBeNull()
  })

  it('wikilinkSource is non-null in wiki mode', () => {
    state.allSpaces.value = [mkSpace('wiki', 'wiki')]
    state.selectedSpace.value = 'wiki'
    const selectedSpace = state.selectedSpace
    const selectedCategory = ref('general')

    const { wikilinkSource } = useNotesEditor({ selectedSpace, selectedCategory })
    expect(wikilinkSource.value).not.toBeNull()
  })

  // ── onWikilinkJump ────────────────────────────────────────────────────────

  it('onWikilinkJump is null in blog mode', () => {
    state.allSpaces.value = [mkSpace('blog', 'blog')]
    state.selectedSpace.value = 'blog'
    const selectedSpace = state.selectedSpace
    const selectedCategory = ref('general')

    const { onWikilinkJump } = useNotesEditor({ selectedSpace, selectedCategory })
    expect(onWikilinkJump.value).toBeNull()
  })

  it('onWikilinkJump is a function in notes mode', () => {
    state.allSpaces.value = [mkSpace('n', 'notes')]
    state.selectedSpace.value = 'n'
    const selectedSpace = state.selectedSpace
    const selectedCategory = ref('general')

    const { onWikilinkJump } = useNotesEditor({ selectedSpace, selectedCategory })
    expect(typeof onWikilinkJump.value).toBe('function')
  })

  // ── createNewNoteInline ───────────────────────────────────────────────────

  it('createNewNoteInline returns null when not in notes mode', async () => {
    state.allSpaces.value = [mkSpace('blog', 'blog')]
    state.selectedSpace.value = 'blog'
    const selectedSpace = state.selectedSpace
    const selectedCategory = ref('general')

    const { createNewNoteInline } = useNotesEditor({ selectedSpace, selectedCategory })
    const result = await createNewNoteInline('test')
    expect(result).toBeNull()
  })

  it('createNewNoteInline returns null when selectedCategory is empty', async () => {
    state.allSpaces.value = [mkSpace('n', 'notes')]
    state.selectedSpace.value = 'n'
    const selectedSpace = state.selectedSpace
    const selectedCategory = ref('')

    const { createNewNoteInline } = useNotesEditor({ selectedSpace, selectedCategory })
    const result = await createNewNoteInline('test')
    expect(result).toBeNull()
  })

  it('createNewNoteInline calls createPost and invalidates cache on success', async () => {
    const { createPost, listPostsLight } = await import('@/api/client')
    vi.mocked(createPost).mockResolvedValue({
      slug: 'my-new-note',
      title: 'my-new-note',
      date: '',
      tags: [],
      summary: null,
      draft: false,
      content_type: 'post',
      publish_at: null,
      visibility: 'public',
      sticky: false,
    })
    vi.mocked(listPostsLight).mockResolvedValue([])

    state.allSpaces.value = [mkSpace('n', 'notes')]
    state.selectedSpace.value = 'n'
    const selectedSpace = state.selectedSpace
    const selectedCategory = ref('docs')

    const { createNewNoteInline } = useNotesEditor({ selectedSpace, selectedCategory })
    const result = await createNewNoteInline('my-new-note')

    expect(result).toEqual({ slug: 'my-new-note' })
    expect(createPost).toHaveBeenCalledWith('n', 'docs', {
      slug: 'my-new-note',
      title: 'my-new-note',
      body: '',
      draft: false,
    })
    // Cache should have been invalidated (refresh called with force=true)
    expect(listPostsLight).toHaveBeenCalledWith('n')
  })

  it('createNewNoteInline catches errors and returns null', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    const failure = new Error('network error')
    try {
      const { createPost } = await import('@/api/client')
      vi.mocked(createPost).mockRejectedValue(failure)

      state.allSpaces.value = [mkSpace('n', 'notes')]
      state.selectedSpace.value = 'n'
      const selectedSpace = state.selectedSpace
      const selectedCategory = ref('docs')

      const { createNewNoteInline } = useNotesEditor({ selectedSpace, selectedCategory })
      const result = await createNewNoteInline('bad-note')
      expect(result).toBeNull()
      expect(log.mock.calls).toEqual([["[notes] inline create failed:", failure]])
    } finally {
      log.mockRestore()
    }
  })

  // ── onMetaRailNavigate ────────────────────────────────────────────────────

  it('onMetaRailNavigate with categorySlug routes directly', () => {
    const selectedSpace = ref('my-space')
    const selectedCategory = ref('docs')

    const { onMetaRailNavigate } = useNotesEditor({ selectedSpace, selectedCategory })
    onMetaRailNavigate('some-note', 'my-category')

    expect(routerPush).toHaveBeenCalledWith('/write/my-space/my-category/some-note')
  })

  it('onMetaRailNavigate without categorySlug looks up via slugInfoMap', async () => {
    const { listPostsLight } = await import('@/api/client')
    vi.mocked(listPostsLight).mockResolvedValue([mkNote('some-note', 'Some Note', 'discovered-cat')])

    const selectedSpace = ref('my-space')
    const selectedCategory = ref('docs')

    const { onMetaRailNavigate, notesCache } = useNotesEditor({ selectedSpace, selectedCategory })
    await notesCache.refresh()
    await nextTick()

    onMetaRailNavigate('some-note')
    expect(routerPush).toHaveBeenCalledWith('/write/my-space/discovered-cat/some-note')
  })

  it('onMetaRailNavigate without categorySlug does nothing for unknown slug', () => {
    const selectedSpace = ref('my-space')
    const selectedCategory = ref('docs')

    const { onMetaRailNavigate } = useNotesEditor({ selectedSpace, selectedCategory })
    onMetaRailNavigate('unknown-slug')

    expect(routerPush).not.toHaveBeenCalled()
  })

  // ── onNavigateToTag ───────────────────────────────────────────────────────

  it('onNavigateToTag sets navigatorSearch to "#<tag>"', async () => {
    const selectedSpace = ref('n')
    const selectedCategory = ref('docs')

    const { onNavigateToTag, navigatorSearch } = useNotesEditor({ selectedSpace, selectedCategory })
    onNavigateToTag('rust')
    await nextTick()

    expect(navigatorSearch.value).toBe('#rust')
  })

  it('onNavigateToTag opens the navigator', async () => {
    localStorage.setItem('sakka:editor:navigator-open', '0') // start closed
    const selectedSpace = ref('n')
    const selectedCategory = ref('docs')

    const { onNavigateToTag, navigatorOpen } = useNotesEditor({ selectedSpace, selectedCategory })
    expect(navigatorOpen.value).toBe(false)

    onNavigateToTag('vue')
    await nextTick()

    expect(navigatorOpen.value).toBe(true)
  })

  // ── navigatorOpen ─────────────────────────────────────────────────────────

  it('navigatorOpen defaults to true when localStorage has no value', () => {
    localStorage.removeItem('sakka:editor:navigator-open')
    const selectedSpace = ref('n')
    const selectedCategory = ref('docs')

    const { navigatorOpen } = useNotesEditor({ selectedSpace, selectedCategory })
    expect(navigatorOpen.value).toBe(true)
  })

  it('navigatorOpen defaults to true when localStorage has "1"', () => {
    localStorage.setItem('sakka:editor:navigator-open', '1')
    const selectedSpace = ref('n')
    const selectedCategory = ref('docs')

    const { navigatorOpen } = useNotesEditor({ selectedSpace, selectedCategory })
    expect(navigatorOpen.value).toBe(true)
  })

  it('navigatorOpen is false when localStorage has "0"', () => {
    localStorage.setItem('sakka:editor:navigator-open', '0')
    const selectedSpace = ref('n')
    const selectedCategory = ref('docs')

    const { navigatorOpen } = useNotesEditor({ selectedSpace, selectedCategory })
    expect(navigatorOpen.value).toBe(false)
  })

  it('navigatorOpen changes persist to localStorage', async () => {
    const selectedSpace = ref('n')
    const selectedCategory = ref('docs')

    const { navigatorOpen } = useNotesEditor({ selectedSpace, selectedCategory })
    navigatorOpen.value = false
    await nextTick()

    expect(localStorage.getItem('sakka:editor:navigator-open')).toBe('0')

    navigatorOpen.value = true
    await nextTick()
    expect(localStorage.getItem('sakka:editor:navigator-open')).toBe('1')
  })
})
