import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { nextTick } from 'vue'
import en from '@/i18n/locales/en.json'
import CommandPalette from './CommandPalette.vue'
import type { SpaceInfo, PostEntry, PostLight } from '@/api/types'
import { noteRoute } from '@/utils/note-paths'
import { dialogCall, fakeUseDialog } from '../../test/fake-use-dialog'

// Focus, Escape, the backdrop and focus return are mood-web's, tested there
// in real browsers.
const useDialog = vi.hoisted(() => vi.fn())
vi.mock('mood-web/vue', () => ({ useDialog }))

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

// ── localStorage mock (happy-dom doesn't expose localStorage by default) ─────

function makeLocalStorageMock(): Storage {
  const store = new Map<string, string>()
  return {
    getItem:    (key: string) => store.get(key) ?? null,
    setItem:    (key: string, value: string) => { store.set(key, String(value)) },
    removeItem: (key: string) => { store.delete(key) },
    clear:      () => { store.clear() },
    get length() { return store.size },
    key: (index: number) => [...store.keys()][index] ?? null,
  }
}

const mockPush = vi.fn()

// Route mock — start with no space param, overridable per test
const mockRouteParams = { space: undefined as string | undefined }
vi.mock('vue-router', () => ({
  useRouter: () => ({ push: mockPush }),
  useRoute:  () => ({ params: mockRouteParams }),
}))

// Mock listPostsLight so tests don't hit the network.
// getMySpacePermission is also mocked — defaults to can_write: true so existing
// tests see the same "New note in <space>" items they expect.
const mockListPostsLight = vi.fn()
const mockGetMySpacePermission = vi.fn(() =>
  Promise.resolve({ space_visibility: 'public', role: 'author', can_read: true, can_write: true }),
)
vi.mock('@/api/client', () => ({
  listPostsLight: (...args: unknown[]) => Reflect.apply(mockListPostsLight, null, args),
  getMySpacePermission: (...args: unknown[]) => Reflect.apply(mockGetMySpacePermission, null, args),
}))

// ── Fixture helpers ──────────────────────────────────────────────────────────

function makeSpace(slug: string, name: string, type: string): SpaceInfo {
  return {
    slug,
    name,
    space_type: type,
    category_count: 0,
    theme: null,
    description: null,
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

function makeNote(slug: string, title: string, category = 'general', updated_at = 1000): PostLight {
  return { slug, title, category_slug: category, updated_at, tags: [], parent_category: null, parent_slug: null }
}

const blogSpace   = makeSpace('blog',    'My Blog', 'blog')
const notesSpace1 = makeSpace('journal', 'Journal', 'notes')
const notesSpace2 = makeSpace('ideas',   'Ideas',   'notes')
const wikiSpace   = makeSpace('wiki',    'My Wiki',  'wiki')

const journalNotes: PostLight[] = [
  makeNote('ownership',     'Ownership',         'lang',  3000),
  makeNote('borrow-owner',  'Borrow Owner',      'lang',  2000),
  makeNote('daily-2026',    'Daily / 2026-05-21','daily', 1000),
]
const ideasNotes: PostLight[] = [
  makeNote('idea-one', 'Big Idea',   'general', 2500),
  makeNote('idea-two', 'Small Idea', 'general', 500),
]
const blogPosts: PostLight[] = [
  makeNote('post-alpha', 'Post Alpha', 'general', 4000),
  makeNote('post-beta',  'Post Beta',  'general', 3500),
]

// ── Mount helper ─────────────────────────────────────────────────────────────

function mountPalette(spaces: SpaceInfo[] = [], posts: PostEntry[] = []) {
  return mount(CommandPalette, {
    props: { spaces, posts },
    global: { plugins: [i18n] },
    attachTo: document.body,
  })
}

// ── Tests ────────────────────────────────────────────────────────────────────

describe('CommandPalette', () => {
  beforeEach(() => {
    useDialog.mockReset()
    useDialog.mockImplementation(fakeUseDialog(vi.fn()))
    mockPush.mockClear()
    mockListPostsLight.mockClear()
    // Default: return empty for any space unless overridden
    mockListPostsLight.mockResolvedValue([])
    // Reset route to no-space context
    mockRouteParams.space = undefined
    // Provide a fresh localStorage mock for each test (happy-dom doesn't expose it)
    vi.stubGlobal('localStorage', makeLocalStorageMock())
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  // ── Legacy "New note in <space>" behavior ────────────────────────────────

  it('shows "New note in <space>" for each notes space even with empty query', async () => {
    mockListPostsLight.mockResolvedValue([])
    const wrapper = mountPalette([blogSpace, notesSpace1, notesSpace2])
    await flushPromises()

    const text = wrapper.text()
    expect(text).toContain('New note in Journal')
    expect(text).toContain('New note in Ideas')
    expect(text).not.toContain('New note in My Blog')
  })

  it('routes to /write/<slug> when a "New note in <space>" command is selected', async () => {
    mockListPostsLight.mockResolvedValue([])
    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const noteItems = wrapper.findAll('button').filter(b => b.text().includes('New note in Journal'))
    expect(noteItems.length).toBeGreaterThan(0)
    await noteItems[0]!.trigger('mousedown')
    expect(mockPush).toHaveBeenCalledWith('/write/journal')
  })

  it('shows no Notes group when there are no notes spaces', async () => {
    mockListPostsLight.mockResolvedValue([])
    const wrapper = mountPalette([blogSpace])
    await flushPromises()

    const text = wrapper.text()
    expect(text).not.toContain('New note in')
  })

  // ── Universal indexing ───────────────────────────────────────────────────

  it('indexes posts from ALL space kinds (blog + notes + wiki), not just notes', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      if (slug === 'blog')    return Promise.resolve(blogPosts)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1, blogSpace])
    await flushPromises()

    expect(mockListPostsLight).toHaveBeenCalledWith('journal', expect.any(Object))
    expect(mockListPostsLight).toHaveBeenCalledWith('blog',    expect.any(Object))

    const text = wrapper.text()
    expect(text).toContain('Ownership')
    expect(text).toContain('Post Alpha')
  })

  it('does NOT index spaces with unrecognized kind', async () => {
    const unknownSpace = makeSpace('custom', 'Custom', 'gallery')
    mockListPostsLight.mockResolvedValue([])

    mountPalette([unknownSpace])
    await flushPromises()

    // Should not have tried to fetch from an unrecognized-kind space
    expect(mockListPostsLight).not.toHaveBeenCalledWith('custom', expect.any(Object))
  })

  // ── Notes indexing on mount ──────────────────────────────────────────────

  it('indexes notes from all notes spaces on mount', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      if (slug === 'ideas')   return Promise.resolve(ideasNotes)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([blogSpace, notesSpace1, notesSpace2])
    await flushPromises()

    expect(mockListPostsLight).toHaveBeenCalledWith('journal', expect.objectContaining({ limit: 100 }))
    expect(mockListPostsLight).toHaveBeenCalledWith('ideas',   expect.objectContaining({ limit: 100 }))

    const text = wrapper.text()
    expect(text).toContain('Ownership')
    expect(text).toContain('Big Idea')
  })

  it('shows CONTENT section with recent posts in empty-query state', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const text = wrapper.text()
    expect(text).toMatch(/content/i)
    expect(text).toContain('Ownership')
    expect(text).toContain('Borrow Owner')
  })

  it('hides CONTENT section entirely when no indexable spaces exist', async () => {
    const unknownSpace = makeSpace('custom', 'Custom', 'gallery')
    mountPalette([unknownSpace])
    await flushPromises()

    expect(mockListPostsLight).not.toHaveBeenCalled()
  })

  // ── Kind-first ranking ───────────────────────────────────────────────────

  it('shows notes-kind posts first when current route is a notes space', async () => {
    // blog posts updated more recently but notes space is current
    const recentBlogPost = makeNote('new-post', 'Very New Post', 'general', 9999)
    const olderNote      = makeNote('old-note', 'Older Note',    'general', 1000)

    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'blog')    return Promise.resolve([recentBlogPost])
      if (slug === 'journal') return Promise.resolve([olderNote])
      return Promise.resolve([])
    })

    mockRouteParams.space = 'journal'

    const wrapper = mountPalette([blogSpace, notesSpace1])
    await flushPromises()

    const buttons = wrapper.findAll('button[data-testid^="palette-result-"]')
    const labels = buttons.map(b => {
      const span = b.find('span.text-sm')
      return span.exists() ? span.text() : b.text()
    })

    const noteIdx  = labels.findIndex(l => l.includes('Older Note'))
    const postIdx  = labels.findIndex(l => l.includes('Very New Post'))
    expect(noteIdx).toBeGreaterThanOrEqual(0)
    expect(postIdx).toBeGreaterThanOrEqual(0)
    // The older note should rank ABOVE the more recent blog post because current kind = notes
    expect(noteIdx).toBeLessThan(postIdx)
  })

  it('shows blog-kind posts first when current route is a blog space', async () => {
    const recentNote = makeNote('recent-note', 'Recent Note',  'general', 9999)
    const olderPost  = makeNote('old-post',    'Older Post',   'general', 1000)

    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve([recentNote])
      if (slug === 'blog')    return Promise.resolve([olderPost])
      return Promise.resolve([])
    })

    mockRouteParams.space = 'blog'

    const wrapper = mountPalette([notesSpace1, blogSpace])
    await flushPromises()

    const buttons = wrapper.findAll('button[data-testid^="palette-result-"]')
    const labels = buttons.map(b => {
      const span = b.find('span.text-sm')
      return span.exists() ? span.text() : b.text()
    })

    const noteIdx = labels.findIndex(l => l.includes('Recent Note'))
    const postIdx = labels.findIndex(l => l.includes('Older Post'))
    expect(noteIdx).toBeGreaterThanOrEqual(0)
    expect(postIdx).toBeGreaterThanOrEqual(0)
    // The older blog post should rank above the more recent note because current kind = blog
    expect(postIdx).toBeLessThan(noteIdx)
  })

  it('uses unbiased recency ordering when no route space is active', async () => {
    const note = makeNote('note-1', 'Older Note',  'general', 1000)
    const post = makeNote('post-1', 'Newer Post',  'general', 9999)

    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve([note])
      if (slug === 'blog')    return Promise.resolve([post])
      return Promise.resolve([])
    })

    // No route space (admin dashboard, etc.)
    mockRouteParams.space = undefined

    const wrapper = mountPalette([notesSpace1, blogSpace])
    await flushPromises()

    const buttons = wrapper.findAll('button[data-testid^="palette-result-"]')
    const labels = buttons.map(b => {
      const span = b.find('span.text-sm')
      return span.exists() ? span.text() : b.text()
    })

    const noteIdx = labels.findIndex(l => l.includes('Older Note'))
    const postIdx = labels.findIndex(l => l.includes('Newer Post'))
    // Newer post should appear first (pure recency, no kind boost)
    expect(postIdx).toBeLessThan(noteIdx)
  })

  // ── Kind badges ──────────────────────────────────────────────────────────

  it('renders Note badge on notes-kind results', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve([makeNote('n', 'Note Title')])
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const badges = wrapper.findAll('span.kind-badge')
    const badge = badges.find(b => b.text() === 'Note')
    expect(badge).toBeDefined()
    expect(badge!.classes()).toContain('badge--notes')
  })

  it('renders Post badge on blog-kind results', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'blog') return Promise.resolve([makeNote('p', 'Post Title')])
      return Promise.resolve([])
    })

    const wrapper = mountPalette([blogSpace])
    await flushPromises()

    const badges = wrapper.findAll('span.kind-badge')
    const badge = badges.find(b => b.text() === 'Post')
    expect(badge).toBeDefined()
    expect(badge!.classes()).toContain('badge--gray')
  })

  it('renders Page badge on wiki-kind results', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'wiki') return Promise.resolve([makeNote('w', 'Wiki Page')])
      return Promise.resolve([])
    })

    const wrapper = mountPalette([wikiSpace])
    await flushPromises()

    const badges = wrapper.findAll('span.kind-badge')
    const badge = badges.find(b => b.text() === 'Page')
    expect(badge).toBeDefined()
    expect(badge!.classes()).toContain('badge--wiki')
  })

  // ── Scope-lock ───────────────────────────────────────────────────────────

  it('scope-lock toggle is hidden when no current space is active', async () => {
    mockListPostsLight.mockResolvedValue([])
    mockRouteParams.space = undefined

    const wrapper = mountPalette([notesSpace1, blogSpace])
    await flushPromises()

    // No scope-lock button should appear
    const scopeBtn = wrapper.findAll('button').find(
      b => b.text().includes('All') || b.text().includes('only'),
    )
    expect(scopeBtn).toBeUndefined()
  })

  it('scope-lock toggle is shown when a current space is active', async () => {
    mockListPostsLight.mockResolvedValue([])
    mockRouteParams.space = 'journal'

    const wrapper = mountPalette([notesSpace1, blogSpace])
    await flushPromises()

    const scopeBtn = wrapper.findAll('button').find(b => b.text().includes('All'))
    expect(scopeBtn).toBeDefined()
  })

  it('scope-lock ON in notes space shows only notes results', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      if (slug === 'blog')    return Promise.resolve(blogPosts)
      return Promise.resolve([])
    })

    mockRouteParams.space = 'journal'
    localStorage.setItem('sakka:palette:scope-lock', 'true')

    const wrapper = mountPalette([notesSpace1, blogSpace])
    await flushPromises()

    const text = wrapper.text()
    expect(text).toContain('Ownership')          // notes — visible
    expect(text).not.toContain('Post Alpha')     // blog  — filtered out
  })

  it('scope-lock ON in blog space shows only blog results', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      if (slug === 'blog')    return Promise.resolve(blogPosts)
      return Promise.resolve([])
    })

    mockRouteParams.space = 'blog'
    localStorage.setItem('sakka:palette:scope-lock', 'true')

    const wrapper = mountPalette([notesSpace1, blogSpace])
    await flushPromises()

    const text = wrapper.text()
    expect(text).toContain('Post Alpha')     // blog — visible
    expect(text).not.toContain('Ownership') // notes — filtered out
  })

  it('scope-lock toggle persists across palette closes (localStorage round-trip)', async () => {
    mockListPostsLight.mockResolvedValue([])
    mockRouteParams.space = 'journal'

    const wrapper = mountPalette([notesSpace1, blogSpace])
    await flushPromises()

    // Should start unlocked
    expect(localStorage.getItem('sakka:palette:scope-lock')).not.toBe('true')

    // Click the scope toggle button
    const scopeBtn = wrapper.findAll('button').find(b => b.text().includes('All'))
    expect(scopeBtn).toBeDefined()
    await scopeBtn!.trigger('mousedown')
    await nextTick()

    // Now persisted as true
    expect(localStorage.getItem('sakka:palette:scope-lock')).toBe('true')

    // A fresh mount should read the persisted value
    const wrapper2 = mountPalette([notesSpace1, blogSpace])
    await flushPromises()
    const scopeBtn2 = wrapper2.findAll('button').find(
      b => b.text().includes('only'),
    )
    expect(scopeBtn2).toBeDefined()
  })

  // ── Ranked filtering ─────────────────────────────────────────────────────

  it('filters notes by query using rankPosts', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const input = wrapper.find('input')
    await input.setValue('own')
    await nextTick()

    const text = wrapper.text()
    expect(text).toContain('Ownership')
    expect(text).toContain('Borrow Owner')
    expect(text).not.toContain('Daily / 2026-05-21')
  })

  it('shows CONTENT section label with count when query is active', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const input = wrapper.find('input')
    await input.setValue('own')
    await nextTick()

    const text = wrapper.text()
    // Should show "Content (2)" — two notes match "own"
    expect(text).toMatch(/content.*2/i)
  })

  it('hides CONTENT section when no content matches the query', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const input = wrapper.find('input')
    await input.setValue('zzznomatch')
    await nextTick()

    const buttons = wrapper.findAll('button')
    const noteButtons = buttons.filter(b =>
      ['Ownership', 'Borrow Owner', 'Daily'].some(t => b.text().includes(t)),
    )
    expect(noteButtons).toHaveLength(0)
  })

  // ── Note routing ─────────────────────────────────────────────────────────

  it('routes to noteRoute(space, category, slug) when a note row is clicked', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve([makeNote('ownership', 'Ownership', 'lang')])
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const ownershipBtn = wrapper.findAll('button').find(b => b.text().includes('Ownership'))
    expect(ownershipBtn).toBeDefined()
    await ownershipBtn!.trigger('mousedown')
    expect(mockPush).toHaveBeenCalledWith('/write/journal/lang/ownership')
  })

  // ── Multi-space attribution ──────────────────────────────────────────────

  it('shows notes from both spaces with correct attribution', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      if (slug === 'ideas')   return Promise.resolve(ideasNotes)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1, notesSpace2])
    await flushPromises()

    const text = wrapper.text()
    expect(text).toContain('Ownership')
    expect(text).toContain('Big Idea')
    expect(text).toContain('Journal')
    expect(text).toContain('Ideas')
  })

  // ── "Create new note" suggestion ─────────────────────────────────────────

  it('shows create-new entries when query does not match an exact slug', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const input = wrapper.find('input')
    await input.setValue('my new idea')
    await nextTick()

    const text = wrapper.text()
    expect(text).toContain('my new idea')
    expect(text).toContain('Journal')
  })

  // ── Legacy new-note filter ────────────────────────────────────────────────

  it('filters new-note commands when query narrows to a matching space', async () => {
    mockListPostsLight.mockResolvedValue([])
    const wrapper = mountPalette([notesSpace1, notesSpace2])
    await flushPromises()

    const input = wrapper.find('input')
    await input.setValue('idea')
    await nextTick()

    const buttons = wrapper.findAll('button')
    const labels = buttons.map(b => b.text())
    expect(labels.some(l => l.includes('New note in Ideas'))).toBe(true)
    expect(labels.some(l => l.includes('New note in Journal'))).toBe(false)
  })

  // ── Error resilience ─────────────────────────────────────────────────────

  it('still renders when one space fetch fails (other space notes shown)', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.reject(new Error('network error'))
      if (slug === 'ideas')   return Promise.resolve(ideasNotes)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1, notesSpace2])
    await flushPromises()

    const text = wrapper.text()
    expect(text).toContain('Big Idea')
  })

  // ── Today's note command ─────────────────────────────────────────────────

  it('shows "Today\'s note in <space>" for each notes space with empty query', async () => {
    mockListPostsLight.mockResolvedValue([])
    const wrapper = mountPalette([blogSpace, notesSpace1, notesSpace2])
    await flushPromises()

    const text = wrapper.text()
    expect(text).toContain("Today's note in Journal")
    expect(text).toContain("Today's note in Ideas")
    expect(text).not.toContain("Today's note in My Blog")
  })

  it('routes to /write/<space>/daily/<YYYY-MM-DD> when Today\'s note is clicked', async () => {
    mockListPostsLight.mockResolvedValue([])
    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const btn = wrapper.findAll('button').find(b => b.text().includes("Today's note in Journal"))
    expect(btn).toBeDefined()
    await btn!.trigger('mousedown')
    expect(mockPush).toHaveBeenCalledWith({ path: expect.stringMatching(/^\/write\/journal\/daily\/\d{4}-\d{2}-\d{2}$/), state: { newNote: true } })
  })

  it('Today\'s note command appears when filtering by "today"', async () => {
    mockListPostsLight.mockResolvedValue([])
    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const input = wrapper.find('input')
    await input.setValue('today')
    await nextTick()

    const text = wrapper.text()
    expect(text).toContain("Today's note in Journal")
  })

  it('Today\'s note command does not appear when there are no notes spaces', async () => {
    mockListPostsLight.mockResolvedValue([])
    const wrapper = mountPalette([blogSpace])
    await flushPromises()

    const text = wrapper.text()
    expect(text).not.toContain("Today's note")
  })

  // ── Space command ────────────────────────────────────────────────────────

  it('opens a space on its home page, /s/<slug>, when its command is chosen', async () => {
    mockListPostsLight.mockResolvedValue([])
    // Space commands are listed in the same pass as the post results, so the
    // palette needs one post to search.
    const post: PostEntry = {
      slug: 'hello', title: 'Hello', date: '2026-01-01', tags: [], draft: false, content_type: 'typst',
      visibility: 'public', sticky: false, space: 'blog', category: 'general',
    }
    const wrapper = mountPalette([blogSpace], [post])
    await flushPromises()

    await wrapper.find('input').setValue('my blog')
    await nextTick()

    const spaceBtn = wrapper.findAll('button').find(b => b.text().includes('My Blog'))
    expect(spaceBtn).toBeDefined()
    await spaceBtn!.trigger('mousedown')
    expect(mockPush).toHaveBeenCalledWith('/s/blog')
  })
})

describe('CommandPalette as a modal dialog', () => {
  beforeEach(() => {
    useDialog.mockReset()
    useDialog.mockImplementation(fakeUseDialog(vi.fn()))
    mockListPostsLight.mockResolvedValue([])
    mockRouteParams.space = undefined
    vi.stubGlobal('localStorage', makeLocalStorageMock())
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('attaches mood-web to its <dialog>, closed by Escape and the backdrop, focus in the search field', () => {
    const wrapper = mountPalette()
    const { target, options } = dialogCall(useDialog)
    expect(wrapper.element.tagName).toBe('DIALOG')
    expect(target.value).toBe(wrapper.element)
    expect(options()).toMatchObject({ closeOnBackdrop: true, initialFocus: wrapper.get('input').element })
    wrapper.unmount()
  })

  it('names its dialog Command palette', () => {
    const wrapper = mountPalette()
    expect(wrapper.element.getAttribute('aria-label')).toBe('Command palette')
    wrapper.unmount()
  })

  it('closes from Escape and the backdrop', () => {
    const wrapper = mountPalette()
    dialogCall(useDialog).options().onRequestClose?.('escape')
    dialogCall(useDialog).options().onRequestClose?.('backdrop')
    expect(wrapper.emitted('close')).toHaveLength(2)
    wrapper.unmount()
  })

  it('leaves Escape in the search field to the dialog, so it closes once', async () => {
    const wrapper = mountPalette()
    await wrapper.get('input').trigger('keydown', { key: 'Escape' })
    expect(wrapper.emitted('close')).toBeUndefined()
    wrapper.unmount()
  })

  it('finds a post anywhere in the list, and shows at most 100 posts of a query', async () => {
    const posts = Array.from({ length: 700 }, (_, i) => ({ slug: `entry-${i}`, title: `Entry ${i}`, space: 'news', category: 'general', tags: [] }) as unknown as PostEntry)
    const wrapper = mountPalette([makeSpace('news', 'News', 'blog')], posts)
    await flushPromises()
    const labels = () => wrapper.findAll('[id^="palette-item-"]').map(item => item.text()).filter(text => text.includes('Entry'))

    await wrapper.get('input').setValue('entry 699')
    expect(labels()).toEqual([expect.stringContaining('Entry 699')])
    await wrapper.get('input').setValue('entry')
    expect(labels()).toHaveLength(100)
    expect(labels()[0]).toContain('Entry 0')

    // Every post matches its space's name, so without an order the oldest one would be cut.
    await wrapper.setProps({ posts: [...posts, { ...posts[0]!, slug: 'about', title: 'Our news' }, { ...posts[0]!, slug: 'news', title: 'News' }] })
    await wrapper.get('input').setValue('news')
    const titles = wrapper.findAll('[id^="palette-item-"]').map(item => item.text())
    expect(titles.filter(text => text.includes('news / general')).slice(0, 3)).toEqual(['Newsnews / general', 'Our newsnews / general', 'Entry 0news / general'])
    wrapper.unmount()
  })

  it('finds a note that is older than the ones in the content section, once', async () => {
    mockListPostsLight.mockResolvedValue([makeNote('new', 'River walk')])
    const note = (slug: string, title: string) => ({ slug, title, space: 'journal', category: 'general', tags: [] }) as unknown as PostEntry
    const spaces = [makeSpace('journal', 'Journal', 'notes')]
    const wrapper = mountPalette(spaces, [note('new', 'River walk'), note('old', 'River mouth')])
    await flushPromises()
    await wrapper.get('input').setValue('river')
    const found = wrapper.findAll('[id^="palette-item-"]').filter(item => item.text().includes('River'))
    expect(found.map(item => item.text())).toEqual([expect.stringContaining('River walk'), expect.stringContaining('River mouth')])
    await found[1]!.trigger('mousedown')
    expect(mockPush).toHaveBeenCalledWith(noteRoute('journal', 'general', 'old'))
    wrapper.unmount()
  })

  it('shows every matching note, also the new ones that the content section has no room for', async () => {
    const slugs = Array.from({ length: 12 }, (_, i) => `n${i}`)
    mockListPostsLight.mockResolvedValue(slugs.map(slug => makeNote(slug, `Meeting ${slug}`)))
    const wrapper = mountPalette([makeSpace('journal', 'Journal', 'notes')],
      slugs.map(slug => ({ slug, title: `Meeting ${slug}`, space: 'journal', category: 'general', tags: [] }) as unknown as PostEntry))
    await flushPromises()
    await wrapper.get('input').setValue('meeting')
    const found = wrapper.findAll('[id^="palette-item-"]').map(item => item.text().match(/Meeting (n\d+)/)?.[1]).filter(Boolean)
    expect(found.sort()).toEqual([...slugs].sort())
  })

  it('finds an old note outside a space while the scope lock is on', async () => {
    localStorage.setItem('sakka:palette:scope-lock', 'true')
    const wrapper = mountPalette([makeSpace('journal', 'Journal', 'notes')],
      [{ slug: 'old', title: 'River mouth', space: 'journal', category: 'general', tags: [] } as unknown as PostEntry])
    await flushPromises()
    await wrapper.get('input').setValue('river')
    expect(wrapper.text()).toContain('River mouth')
  })

  it('finds a space, and does not say that there are no results, while the posts are loading', async () => {
    const wrapper = mountPalette([makeSpace('journal', 'Journal', 'blog')])
    await wrapper.setProps({ postsLoading: true })
    await flushPromises()
    await wrapper.get('input').setValue('journal')
    expect(wrapper.find('[id^="palette-item-"] .i-carbon-categories').exists()).toBe(true)
    await wrapper.get('input').setValue('nothing like it')
    expect([wrapper.text().includes('No results'), wrapper.find('.animate-spin').exists()]).toEqual([false, true])
    await wrapper.setProps({ postsLoading: false })
    expect([wrapper.text().includes('No results'), wrapper.find('.animate-spin').exists()]).toEqual([true, false])
  })
})
