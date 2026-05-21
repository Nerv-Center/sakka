import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { nextTick } from 'vue'
import en from '@/i18n/locales/en.json'
import CommandPalette from './CommandPalette.vue'
import type { SpaceInfo, PostEntry, PostLight } from '@/api/types'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

const mockPush = vi.fn()
vi.mock('vue-router', () => ({
  useRouter: () => ({ push: mockPush }),
}))

// Mock listPostsLight so tests don't hit the network
const mockListPostsLight = vi.fn()
vi.mock('@/api/client', () => ({
  listPostsLight: (...args: unknown[]) => mockListPostsLight(...args),
}))

// ── Fixture helpers ──────────────────────────────────────────────────────────

function makeSpace(slug: string, name: string, type: string): SpaceInfo {
  return {
    slug,
    name,
    space_type: type,
    theme: null,
    description: null,
    layout: null,
    cover: null,
    cover_display: null,
    cover_remix_id: null,
    visibility: 'public',
    default_visibility: null,
    default_license: null,
    backend_name: null,
    git_remote: null,
  }
}

function makeNote(slug: string, title: string, category = 'general', updated_at = 1000): PostLight {
  return { slug, title, category_slug: category, updated_at, tags: [] }
}

const blogSpace   = makeSpace('blog',    'My Blog', 'blog')
const notesSpace1 = makeSpace('journal', 'Journal', 'notes')
const notesSpace2 = makeSpace('ideas',   'Ideas',   'notes')

const journalNotes: PostLight[] = [
  makeNote('ownership',     'Ownership',         'lang',  3000),
  makeNote('borrow-owner',  'Borrow Owner',      'lang',  2000),
  makeNote('daily-2026',    'Daily / 2026-05-21','daily', 1000),
]
const ideasNotes: PostLight[] = [
  makeNote('idea-one', 'Big Idea',   'general', 2500),
  makeNote('idea-two', 'Small Idea', 'general', 500),
]

// ── Mount helper ─────────────────────────────────────────────────────────────

function mountPalette(spaces: SpaceInfo[] = [], posts: PostEntry[] = []) {
  return mount(CommandPalette, {
    props: { spaces, posts },
    global: {
      plugins: [i18n],
      stubs: { Teleport: true },
    },
    attachTo: document.body,
  })
}

// ── Tests ────────────────────────────────────────────────────────────────────

describe('CommandPalette', () => {
  beforeEach(() => {
    mockPush.mockClear()
    mockListPostsLight.mockClear()
    // Default: return empty for any space unless overridden
    mockListPostsLight.mockResolvedValue([])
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
    await noteItems[0].trigger('mousedown')
    expect(mockPush).toHaveBeenCalledWith('/write/journal')
  })

  it('shows no Notes group when there are no notes spaces', async () => {
    mockListPostsLight.mockResolvedValue([])
    const wrapper = mountPalette([blogSpace])
    await flushPromises()

    const text = wrapper.text()
    expect(text).not.toContain('New note in')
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

    // Both spaces should have been fetched
    expect(mockListPostsLight).toHaveBeenCalledWith('journal', expect.objectContaining({ limit: 100 }))
    expect(mockListPostsLight).toHaveBeenCalledWith('ideas',   expect.objectContaining({ limit: 100 }))

    // Notes should appear in the Notes section
    const text = wrapper.text()
    expect(text).toContain('Ownership')
    expect(text).toContain('Big Idea')
  })

  it('shows NOTES section with recent notes in empty-query state', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const text = wrapper.text()
    // Notes section header present
    expect(text).toMatch(/Notes/i)
    // Recent notes visible
    expect(text).toContain('Ownership')
    expect(text).toContain('Borrow Owner')
  })

  it('hides NOTES section entirely when no notes spaces exist', async () => {
    const wrapper = mountPalette([blogSpace])
    await flushPromises()

    // listPostsLight should not be called for a non-notes space
    expect(mockListPostsLight).not.toHaveBeenCalled()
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
    // Daily note does not match "own"
    expect(text).not.toContain('Daily / 2026-05-21')
  })

  it('shows NOTES section label with count when query is active', async () => {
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
    // Should show "Notes (2)" or similar — two notes match "own"
    expect(text).toMatch(/notes.*2/i)
  })

  it('hides NOTES section when no notes match the query', async () => {
    mockListPostsLight.mockImplementation((slug: string) => {
      if (slug === 'journal') return Promise.resolve(journalNotes)
      return Promise.resolve([])
    })

    const wrapper = mountPalette([notesSpace1])
    await flushPromises()

    const input = wrapper.find('input')
    await input.setValue('zzznomatch')
    await nextTick()

    // Notes section absent (no results)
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
    // Notes from both spaces present
    expect(text).toContain('Ownership')
    expect(text).toContain('Big Idea')
    // Both space names appear as sub-labels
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
    // Journal doesn't match "idea"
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
    // Ideas notes still visible despite journal failing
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
    expect(mockPush).toHaveBeenCalledWith(expect.stringMatching(/^\/write\/journal\/daily\/\d{4}-\d{2}-\d{2}$/))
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
})
