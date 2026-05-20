import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import { nextTick } from 'vue'
import en from '@/i18n/locales/en.json'
import CommandPalette from './CommandPalette.vue'
import type { SpaceInfo, PostEntry } from '@/api/types'

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

const mockPush = vi.fn()
vi.mock('vue-router', () => ({
  useRouter: () => ({ push: mockPush }),
}))

// Minimal SpaceInfo stubs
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

const blogSpace = makeSpace('blog', 'My Blog', 'blog')
const notesSpace1 = makeSpace('journal', 'Journal', 'notes')
const notesSpace2 = makeSpace('ideas', 'Ideas', 'notes')

describe('CommandPalette', () => {
  beforeEach(() => { mockPush.mockClear() })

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

  it('shows "New note in <space>" for each notes space even with empty query', () => {
    const wrapper = mountPalette([blogSpace, notesSpace1, notesSpace2])

    // Should have two new-note items, not one for the blog space
    const items = wrapper.findAll('[id^="palette-item-"]')
    const labels = items.map(i => i.text())
    expect(labels.some(l => l.includes('New note in Journal'))).toBe(true)
    expect(labels.some(l => l.includes('New note in Ideas'))).toBe(true)
    expect(labels.some(l => l.includes('New note in My Blog'))).toBe(false)
  })

  it('routes to /write/<slug> when a "New note in <space>" command is selected', async () => {
    const wrapper = mountPalette([notesSpace1])

    // Find the new-note item button and click it
    const noteItems = wrapper.findAll('button').filter(b => b.text().includes('New note in Journal'))
    expect(noteItems.length).toBeGreaterThan(0)
    await noteItems[0].trigger('mousedown')
    expect(mockPush).toHaveBeenCalledWith('/write/journal')
  })

  it('filters new-note commands when query narrows to a matching space', async () => {
    const wrapper = mountPalette([notesSpace1, notesSpace2])
    const input = wrapper.find('input')
    await input.setValue('idea')
    await nextTick()

    const buttons = wrapper.findAll('button')
    const labels = buttons.map(b => b.text())
    expect(labels.some(l => l.includes('New note in Ideas'))).toBe(true)
    // Journal doesn't match "idea"
    expect(labels.some(l => l.includes('New note in Journal'))).toBe(false)
  })

  it('shows no Notes group when there are no notes spaces', () => {
    const wrapper = mountPalette([blogSpace])
    const text = wrapper.text()
    expect(text).not.toContain('New note in')
    // Notes group header should not appear
    expect(text).not.toMatch(/^Notes$/m)
  })
})
