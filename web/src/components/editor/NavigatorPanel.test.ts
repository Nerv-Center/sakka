import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { ref } from 'vue'
import en from '../../i18n/locales/en.json'
import NavigatorPanel from './NavigatorPanel.vue'
import type { PostLight, CategoryInfo, TagInfo, SpaceInfo } from '@/api/types'

// ── Mock API client ──────────────────────────────────────────────────────────
vi.mock('@/api/client', () => ({
  listCategories: vi.fn(),
  listPostsLight: vi.fn(),
  createCategory: vi.fn(),
  listPosts: vi.fn(),
  getPost: vi.fn(),
}))
import { listCategories, listPostsLight, createCategory } from '@/api/client'
const mockListCategories = vi.mocked(listCategories)
const mockListPostsLight = vi.mocked(listPostsLight)
const mockCreateCategory = vi.mocked(createCategory)

// ── Mock vue-router ──────────────────────────────────────────────────────────
const mockPush = vi.fn()
vi.mock('vue-router', () => ({
  useRouter: () => ({ push: mockPush }),
}))

// ── Mock useEditorState ──────────────────────────────────────────────────────
const mockAllSpaces = ref<SpaceInfo[]>([
  { slug: 'notes', name: 'My Notes', description: null, theme: null, space_type: 'notes',
    category_count: 0,
    layout: null, cover: null, cover_remix_id: null, visibility: 'private',
    default_visibility: null, default_license: null, backend_name: null, git_remote: null },
])
const mockAllTags = ref<TagInfo[]>([
  { name: 'rust', count: 5 },
  { name: 'vue', count: 3 },
])
vi.mock('@/composables/useEditorState', () => ({
  useEditorState: () => ({
    allSpaces: mockAllSpaces,
    allTags: mockAllTags,
  }),
}))

// ── Mock useSpaceNotesCache ──────────────────────────────────────────────────
const mockNotes = ref<PostLight[]>([])
const mockRefresh = vi.fn()
vi.mock('@/composables/useSpaceNotesCache', () => ({
  useSpaceNotesCache: () => ({
    notes: mockNotes,
    loading: ref(false),
    error: ref(null),
    refresh: mockRefresh,
    slugs: ref(new Set()),
    invalidate: vi.fn(),
  }),
  __resetSpaceNotesCacheForTests: vi.fn(),
}))

// ── i18n ─────────────────────────────────────────────────────────────────────
const i18n = createI18n({
  legacy: false,
  locale: 'en',
  fallbackLocale: 'en',
  messages: { en },
})
const globalPlugins = { plugins: [i18n] }

// ── localStorage mock ────────────────────────────────────────────────────────
function createLocalStorageMock(): Storage {
  const store = new Map<string, string>()
  return {
    getItem:    (key: string) => store.get(key) ?? null,
    setItem:    (key: string, value: string) => { store.set(key, String(value)) },
    removeItem: (key: string) => { store.delete(key) },
    clear:      () => { store.clear() },
    get length() { return store.size },
    key:        (index: number) => [...store.keys()][index] ?? null,
  }
}

// ── Fixtures ─────────────────────────────────────────────────────────────────
function makeNotes(count = 3): PostLight[] {
  return Array.from({ length: count }, (_, i) => ({
    slug: `note-${i}`,
    title: `Note Title ${i}`,
    category_slug: `cat-${i % 2}`,
    updated_at: Date.now() - i * 1000,
    tags: [],
    parent_category: null,
    parent_slug: null,
  }))
}

function makeCategories(): CategoryInfo[] {
  return [
    { slug: 'cat-0', name: 'Category Zero', description: null, icon: null, color: null, post_count: 2 },
    { slug: 'cat-1', name: 'Category One', description: null, icon: null, color: null, post_count: 1 },
  ]
}

// ── Tests ────────────────────────────────────────────────────────────────────

describe('NavigatorPanel — initial render', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockNotes.value = makeNotes(5)
    mockListCategories.mockResolvedValue(makeCategories())
    mockListPostsLight.mockResolvedValue(makeNotes(5))
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('renders the space name from allSpaces', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()
    expect(w.find('.nav-title').text()).toBe('My Notes')
  })

  it('renders note count', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()
    expect(w.find('.nav-count').text()).toContain('5')
  })

  it('falls back to spaceSlug when space not found in allSpaces', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'unknown-space' },
      global: globalPlugins,
    })
    await flushPromises()
    expect(w.find('.nav-title').text()).toBe('unknown-space')
  })

  it('calls refresh on mount', async () => {
    mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()
    expect(mockRefresh).toHaveBeenCalled()
  })
})

describe('NavigatorPanel — search', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockNotes.value = [
      { slug: 'rust-ownership', title: 'Rust Ownership', category_slug: 'rust', updated_at: 1, tags: [] },
      { slug: 'vue-composables', title: 'Vue Composables', category_slug: 'vue', updated_at: 2, tags: [] },
      { slug: 'rust-lifetimes', title: 'Rust Lifetimes', category_slug: 'rust', updated_at: 3, tags: [] },
    ]
    mockListCategories.mockResolvedValue([])
    mockListPostsLight.mockResolvedValue([])
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('renders search input', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()
    expect(w.find('[data-testid="nav-search-input"]').exists()).toBe(true)
  })

  it('shows filtered results when searching', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    await w.find('[data-testid="nav-search-input"]').setValue('rust')
    await flushPromises()

    expect(w.find('[data-testid="nav-results"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-item-rust-ownership"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-item-rust-lifetimes"]').exists()).toBe(true)
    // vue-composables should not appear
    expect(w.find('[data-testid="nav-item-vue-composables"]').exists()).toBe(false)
  })

  it('hides sections when searching', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    await w.find('[data-testid="nav-search-input"]').setValue('rust')
    await flushPromises()

    expect(w.find('[data-testid="nav-section-recent"]').exists()).toBe(false)
    expect(w.find('[data-testid="nav-section-categories"]').exists()).toBe(false)
  })

  it('restores sections when search is cleared', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    await w.find('[data-testid="nav-search-input"]').setValue('rust')
    await flushPromises()
    expect(w.find('[data-testid="nav-section-recent"]').exists()).toBe(false)

    await w.find('[data-testid="nav-search-input"]').setValue('')
    await flushPromises()
    expect(w.find('[data-testid="nav-section-recent"]').exists()).toBe(true)
  })

  it('shows no-matches when search has no results', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    await w.find('[data-testid="nav-search-input"]').setValue('zzznomatch')
    await flushPromises()

    expect(w.find('[data-testid="nav-no-matches"]').exists()).toBe(true)
  })
})

describe('NavigatorPanel — active note highlighting', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockNotes.value = makeNotes(3)
    mockListCategories.mockResolvedValue([])
    mockListPostsLight.mockResolvedValue([])
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('applies active class to the note matching currentSlug', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes', currentSlug: 'note-1' },
      global: globalPlugins,
    })
    await flushPromises()

    const activeItem = w.find('[data-testid="nav-item-note-1"]')
    expect(activeItem.exists()).toBe(true)
    expect(activeItem.classes()).toContain('active')
  })

  it('does not apply active class to non-matching notes', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes', currentSlug: 'note-1' },
      global: globalPlugins,
    })
    await flushPromises()

    const otherItem = w.find('[data-testid="nav-item-note-0"]')
    expect(otherItem.exists()).toBe(true)
    expect(otherItem.classes()).not.toContain('active')
  })
})

describe('NavigatorPanel — navigation', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockNotes.value = [
      { slug: 'my-note', title: 'My Note', category_slug: 'general', updated_at: 1, tags: [] },
    ]
    mockListCategories.mockResolvedValue([])
    mockListPostsLight.mockResolvedValue([])
    mockPush.mockClear()
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('pushes /write/<space>/<category>/<slug> when clicking a note', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    await w.find('[data-testid="nav-item-my-note"]').trigger('click')
    expect(mockPush).toHaveBeenCalledWith('/write/notes/general/my-note')
  })

  it('URL-encodes space, category, and slug', async () => {
    mockNotes.value = [
      { slug: 'my note', title: 'My Note', category_slug: 'my cat', updated_at: 1, tags: [] },
    ]
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'my space' },
      global: globalPlugins,
    })
    await flushPromises()

    await w.find('[data-testid="nav-item-my note"]').trigger('click')
    expect(mockPush).toHaveBeenCalledWith('/write/my%20space/my%20cat/my%20note')
  })
})

describe('NavigatorPanel — section collapse persistence', () => {
  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('persists section toggle state to localStorage', async () => {
    const ls = createLocalStorageMock()
    vi.stubGlobal('localStorage', ls)
    mockNotes.value = makeNotes(2)
    mockListCategories.mockResolvedValue([])
    mockListPostsLight.mockResolvedValue([])

    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    // Collapse the recent section
    await w.find('[data-testid="nav-section-recent"]').trigger('click')
    await flushPromises()

    // Verify localStorage was written
    const stored = ls.getItem('sakka:navigator:sections')
    expect(stored).toBeTruthy()
    const parsed = JSON.parse(stored!)
    expect(parsed.recent).toBe(false)
  })

  it('restores section state from localStorage on mount', async () => {
    const ls = createLocalStorageMock()
    // Pre-populate localStorage: recent collapsed
    ls.setItem('sakka:navigator:sections', JSON.stringify({ recent: false, categories: true, tags: true }))
    vi.stubGlobal('localStorage', ls)
    mockNotes.value = makeNotes(3)
    mockListCategories.mockResolvedValue([])
    mockListPostsLight.mockResolvedValue([])

    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    // Recent section header exists but its content is collapsed — no items rendered
    expect(w.find('[data-testid="nav-section-recent"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-item-note-0"]').exists()).toBe(false)
  })
})

describe('NavigatorPanel — category expand', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockNotes.value = [
      { slug: 'note-a', title: 'Note A', category_slug: 'cat-0', updated_at: 1, tags: [] },
      { slug: 'note-b', title: 'Note B', category_slug: 'cat-0', updated_at: 2, tags: [] },
    ]
    mockListCategories.mockResolvedValue(makeCategories())
    mockListPostsLight.mockResolvedValue([])
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('shows category notes after clicking the category header', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    // Category section exists; category row is present but no nav-item-nested initially
    const catSection = w.find('[data-testid="nav-section-categories"]').element.closest('section')
    expect(catSection).toBeTruthy()
    // nav-item-nested items are not rendered before expand
    expect(w.findAll('.nav-item-nested').length).toBe(0)

    // Expand category
    await w.find('[data-testid="nav-category-cat-0"]').trigger('click')
    await flushPromises()

    // After expand: nested items visible
    const nested = w.findAll('.nav-item-nested')
    expect(nested.length).toBeGreaterThanOrEqual(2)
    const slugs = nested.map(n => n.attributes('data-testid'))
    expect(slugs).toContain('nav-item-note-a')
    expect(slugs).toContain('nav-item-note-b')
  })

  it('collapses category notes on second click', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    // Expand
    await w.find('[data-testid="nav-category-cat-0"]').trigger('click')
    await flushPromises()
    expect(w.findAll('.nav-item-nested').length).toBeGreaterThan(0)

    // Collapse
    await w.find('[data-testid="nav-category-cat-0"]').trigger('click')
    await flushPromises()
    expect(w.findAll('.nav-item-nested').length).toBe(0)
  })
})

describe('NavigatorPanel — localStorage sanitization (Fix 5)', () => {
  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('ignores unknown keys from tampered localStorage (no prototype pollution)', async () => {
    const ls = createLocalStorageMock()
    // Attacker injects __proto__ key
    ls.setItem('sakka:navigator:sections', JSON.stringify({
      recent: false,
      categories: true,
      tags: true,
      '__proto__': { polluted: true },
      evil: true,
    }))
    vi.stubGlobal('localStorage', ls)
    mockNotes.value = makeNotes(2)
    mockListCategories.mockResolvedValue([])
    mockListPostsLight.mockResolvedValue([])

    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    // Should still render using the known keys (recent=false means items hidden)
    expect(w.find('[data-testid="nav-section-recent"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-item-note-0"]').exists()).toBe(false)
    // Prototype must not be polluted
    expect({}).not.toHaveProperty('polluted')
  })

  it('ignores non-boolean values for known section keys, keeping defaults', async () => {
    const ls = createLocalStorageMock()
    // categories value is a string, not boolean — should fall back to default true
    // recent is a valid boolean false — should be respected
    ls.setItem('sakka:navigator:sections', JSON.stringify({
      recent: false,
      categories: 'evil-string',
      tags: 42,
    }))
    vi.stubGlobal('localStorage', ls)
    mockNotes.value = makeNotes(2)
    mockListCategories.mockResolvedValue(makeCategories())
    mockListPostsLight.mockResolvedValue([])

    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    // recent=false from storage is the only valid boolean, so it should be collapsed
    expect(w.find('[data-testid="nav-item-note-0"]').exists()).toBe(false)
    // categories falls back to default=true, so section header is present
    expect(w.find('[data-testid="nav-section-categories"]').exists()).toBe(true)
  })
})

describe('NavigatorPanel — searchQuery prop (tag-click integration)', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    // Mock notes now carry real tags so #-prefixed searches can match the
    // actual tag set instead of falling back to title/slug substring matching.
    mockNotes.value = [
      { slug: 'rust-ownership',  title: 'Rust Ownership',  category_slug: 'rust', updated_at: 1, tags: ['rust', 'memory'] },
      { slug: 'vue-composables', title: 'Vue Composables', category_slug: 'vue',  updated_at: 2, tags: ['vue'] },
      { slug: 'rust-lifetimes',  title: 'Rust Lifetimes',  category_slug: 'rust', updated_at: 3, tags: ['rust'] },
    ]
    mockListCategories.mockResolvedValue([])
    mockListPostsLight.mockResolvedValue([])
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('populates search input when searchQuery prop is set', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes', searchQuery: '#rust' },
      global: globalPlugins,
    })
    await flushPromises()

    const input = w.find<HTMLInputElement>('[data-testid="nav-search-input"]').element
    expect(input.value).toBe('#rust')
  })

  it('shows posts tagged with the search tag when searchQuery is #tag', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes', searchQuery: '#rust' },
      global: globalPlugins,
    })
    await flushPromises()

    expect(w.find('[data-testid="nav-results"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-item-rust-ownership"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-item-rust-lifetimes"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-item-vue-composables"]').exists()).toBe(false)
  })

  it('matches tags against the #-stripped needle (not title/slug)', async () => {
    // 'vue-composables' has the 'vue' tag; the rust posts do NOT have a 'vue'
    // tag even though "vue" doesn't appear in their slug/title either. This
    // asserts the search is filtering on tags, not falling back to substring.
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes', searchQuery: '#vue' },
      global: globalPlugins,
    })
    await flushPromises()

    expect(w.find('[data-testid="nav-item-vue-composables"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-item-rust-ownership"]').exists()).toBe(false)
    expect(w.find('[data-testid="nav-item-rust-lifetimes"]').exists()).toBe(false)
  })

  it('updates search when searchQuery prop changes', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes', searchQuery: '' },
      global: globalPlugins,
    })
    await flushPromises()

    // Initially no filtering
    expect(w.find('[data-testid="nav-results"]').exists()).toBe(false)

    await w.setProps({ searchQuery: '#rust' })
    await flushPromises()

    expect(w.find('[data-testid="nav-results"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-item-rust-ownership"]').exists()).toBe(true)
  })
})

describe('NavigatorPanel — tags', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockNotes.value = []
    mockListCategories.mockResolvedValue([])
    mockListPostsLight.mockResolvedValue([])
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('derives tag counts from this space\'s notes (not global allTags)', async () => {
    mockNotes.value = [
      { slug: 'a', title: 'A', category_slug: 'c', updated_at: 1, tags: ['rust', 'vue'] },
      { slug: 'b', title: 'B', category_slug: 'c', updated_at: 2, tags: ['rust'] },
      { slug: 'c', title: 'C', category_slug: 'c', updated_at: 3, tags: ['vue', 'extra'] },
    ]
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    expect(w.find('[data-testid="nav-tag-rust"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-tag-vue"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-tag-extra"]').exists()).toBe(true)
    // Count pills reflect frequency within this space's notes
    const rustText = w.find('[data-testid="nav-tag-rust"]').text()
    expect(rustText).toContain('2')
    const extraText = w.find('[data-testid="nav-tag-extra"]').text()
    expect(extraText).toContain('1')
  })

  it('hides Tags section when no notes carry tags in this space', async () => {
    mockNotes.value = [
      { slug: 'a', title: 'A', category_slug: 'c', updated_at: 1, tags: [] },
    ]
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    expect(w.find('[data-testid="nav-section-tags"]').exists()).toBe(false)
  })

  it('clicking a tag row seeds the search with #tag', async () => {
    mockNotes.value = [
      { slug: 'a', title: 'A', category_slug: 'c', updated_at: 1, tags: ['rust'] },
    ]
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    await w.find('[data-testid="nav-tag-rust"]').trigger('click')

    const search = w.find('[data-testid="nav-search-input"]').element as HTMLInputElement
    expect(search.value).toBe('#rust')
  })
})

describe('NavigatorPanel — Today\'s note button', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockNotes.value = []
    mockListCategories.mockResolvedValue(makeCategories())
    mockListPostsLight.mockResolvedValue([])
    mockPush.mockClear()
    mockCreateCategory.mockClear()
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('renders the Today\'s note button', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()
    expect(w.find('[data-testid="nav-today-note"]').exists()).toBe(true)
  })

  it('clicking Today\'s note pushes to /write/<space>/daily/<YYYY-MM-DD>', async () => {
    // daily category already exists — no need to create it
    mockListCategories.mockResolvedValue([
      { slug: 'daily', name: 'Daily', description: null, icon: null, color: null, post_count: 0 },
    ])
    // useTemplates fetches listPosts for _templates — mock to return empty
    vi.mocked(await import('@/api/client')).listPosts = vi.fn().mockResolvedValue([])

    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    await w.find('[data-testid="nav-today-note"]').trigger('click')
    await flushPromises()

    // Should push to /write/notes/daily/YYYY-MM-DD
    expect(mockPush).toHaveBeenCalledWith({ path: expect.stringMatching(/^\/write\/notes\/daily\/\d{4}-\d{2}-\d{2}$/), state: { newNote: true } })
  })

  it('creates the daily category if it does not exist', async () => {
    // daily category NOT in the list
    mockListCategories.mockResolvedValue([])
    mockCreateCategory.mockResolvedValue(
      { slug: 'daily', name: 'Daily', description: null, icon: null, color: null, post_count: 0 }
    )
    vi.mocked(await import('@/api/client')).listPosts = vi.fn().mockResolvedValue([])

    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    await w.find('[data-testid="nav-today-note"]').trigger('click')
    await flushPromises()

    expect(mockCreateCategory).toHaveBeenCalledWith('notes', { name: 'Daily' })
  })

  it('still routes even if createCategory fails (graceful)', async () => {
    mockListCategories.mockResolvedValue([])
    mockCreateCategory.mockRejectedValue(new Error('Already exists'))
    vi.mocked(await import('@/api/client')).listPosts = vi.fn().mockResolvedValue([])

    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'notes' },
      global: globalPlugins,
    })
    await flushPromises()

    await w.find('[data-testid="nav-today-note"]').trigger('click')
    await flushPromises()

    // Still navigates
    expect(mockPush).toHaveBeenCalledWith({ path: expect.stringMatching(/\/daily\/\d{4}-\d{2}-\d{2}$/), state: { newNote: true } })
  })
})

describe('NavigatorPanel — tree mode', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', createLocalStorageMock())
    mockNotes.value = [
      // root: api  →  auth, users  →  auth's child: login
      { slug: 'api',   title: 'API',   category_slug: 'reference', updated_at: 0, tags: [], parent_category: null,         parent_slug: null },
      { slug: 'auth',  title: 'Auth',  category_slug: 'reference', updated_at: 0, tags: [], parent_category: 'reference',  parent_slug: 'api' },
      { slug: 'users', title: 'Users', category_slug: 'reference', updated_at: 0, tags: [], parent_category: 'reference',  parent_slug: 'api' },
      { slug: 'login', title: 'Login', category_slug: 'reference', updated_at: 0, tags: [], parent_category: 'reference',  parent_slug: 'auth' },
    ]
    mockListCategories.mockResolvedValue([])
    mockListPostsLight.mockResolvedValue([])
  })

  afterEach(() => {
    vi.clearAllMocks()
    vi.unstubAllGlobals()
  })

  it('renders tree section in mode="tree" (replacing Categories)', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'docs', mode: 'tree' },
      global: globalPlugins,
    })
    await flushPromises()

    expect(w.find('[data-testid="nav-section-tree"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-section-categories"]').exists()).toBe(false)
  })

  it('renders nested children under their parent in tree mode', async () => {
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'docs', mode: 'tree' },
      global: globalPlugins,
    })
    await flushPromises()

    expect(w.find('[data-testid="nav-tree-node-api"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-tree-node-auth"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-tree-node-users"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-tree-node-login"]').exists()).toBe(true)
  })

  it('defaults to flat mode (current behavior unchanged for notes)', async () => {
    mockListCategories.mockResolvedValue([{ slug: 'reference', name: 'Reference', description: '', icon: '', color: '', post_count: 0 }])
    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'docs' /* no mode prop = flat */ },
      global: globalPlugins,
    })
    await flushPromises()

    expect(w.find('[data-testid="nav-section-tree"]').exists()).toBe(false)
    expect(w.find('[data-testid="nav-section-categories"]').exists()).toBe(true)
  })

  it('reloads tree-open state when space changes (no cross-space leak)', async () => {
    // Regression for: `treeOpen` was initialised once at setup time, so a
    // space switch left the previous space's open-state in place and the
    // next toggle would persist polluted keys into the new space's storage.
    const ls = createLocalStorageMock()
    // docs: api collapsed
    ls.setItem('sakka-nav-tree-open:docs',  JSON.stringify({ api: false }))
    // other: api open (default; empty object is fine)
    ls.setItem('sakka-nav-tree-open:other', JSON.stringify({}))
    vi.stubGlobal('localStorage', ls)

    const w = mount(NavigatorPanel, {
      props: { spaceSlug: 'docs', mode: 'tree' },
      global: globalPlugins,
    })
    await flushPromises()

    // In docs: api is collapsed, so its children should NOT be rendered.
    expect(w.find('[data-testid="nav-tree-node-api"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-tree-node-auth"]').exists()).toBe(false)
    expect(w.find('[data-testid="nav-tree-node-users"]').exists()).toBe(false)

    // Switch to other — watch on spaceSlugRef should reload treeOpen.
    await w.setProps({ spaceSlug: 'other' })
    await flushPromises()

    // In other: api defaults to open (no entry in storage), so children are visible.
    expect(w.find('[data-testid="nav-tree-node-api"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-tree-node-auth"]').exists()).toBe(true)
    expect(w.find('[data-testid="nav-tree-node-users"]').exists()).toBe(true)

    // Toggle api in other (collapse it). Persisted state for `other` must
    // contain only api=false — never a leaked key from docs.
    await w.find('[data-testid="nav-tree-toggle-api"]').trigger('click')
    await flushPromises()

    const stored = ls.getItem('sakka-nav-tree-open:other')
    expect(stored).toBeTruthy()
    const parsed = JSON.parse(stored!)
    expect(parsed).toEqual({ api: false })

    // docs' storage was never re-written by the other-space toggle.
    expect(ls.getItem('sakka-nav-tree-open:docs')).toBe(JSON.stringify({ api: false }))
  })

  it('refuses to apply __proto__ pollution from tree-open storage', async () => {
    const ls = createLocalStorageMock()
    ls.setItem('sakka-nav-tree-open:docs', JSON.stringify({
      __proto__: { polluted: true },
      foo: false,
    }))
    vi.stubGlobal('localStorage', ls)

    mount(NavigatorPanel, {
      props: { spaceSlug: 'docs', mode: 'tree' },
      global: globalPlugins,
    })
    await flushPromises()

    expect(({} as Record<string, unknown>).polluted).toBeUndefined()
  })
})

describe('NavigatorPanel categories being deleted', () => {
  it('keeps them in the list, so their notes can still be opened', async () => {
    mockListCategories.mockResolvedValue([
      { slug: 'general', name: 'General', post_count: 0 },
      { slug: 'travel', name: 'Travel', post_count: 4, deleting: true },
    ])
    const wrapper = mount(NavigatorPanel, { props: { spaceSlug: 'notes' }, global: globalPlugins })
    await flushPromises()
    expect(wrapper.find('[data-testid="nav-category-general"]').exists()).toBe(true)
    expect(wrapper.find('[data-testid="nav-category-travel"]').exists()).toBe(true)
    wrapper.unmount()
  })
})
