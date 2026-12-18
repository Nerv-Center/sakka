import { afterEach, describe, it, expect, vi } from 'vitest'
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { createI18n } from 'vue-i18n'
import en from '@/i18n/locales/en.json'
vi.mock('@/api/media-tags', () => ({ getMediaTags: vi.fn().mockResolvedValue({ tags: [], rating: null, rating_options: [], can_edit: false, editable_lists: [] }), updateMediaTags: vi.fn(), searchMediaTagOptions: vi.fn() }))
vi.mock('vue-router', () => ({ useRouter: () => ({ push: vi.fn() }) }))
const api = vi.hoisted(() => ({
  getMediaMetadata: vi.fn(async () => ({ alt_text: null, caption: null, focal: null, can_edit: false })),
  updateMediaMetadata: vi.fn(),
}))
vi.mock('@/api/media-metadata', () => api)
import MediaDetailPanel from './MediaDetailPanel.vue'
import MediaFileDetails from './MediaFileDetails.vue'
import type { AdminMediaEntry } from '@/api/types'

enableAutoUnmount(afterEach)

const i18n = createI18n({ legacy: false, locale: 'en', fallbackLocale: 'en', messages: { en } })

function file(overrides: Partial<AdminMediaEntry> = {}): AdminMediaEntry {
  return {
    filename: 'notes.pdf', content_type: 'application/pdf', size: 1024, sha256: 'abc', uploaded_at: 0,
    url: '/media/notes.pdf', backend: 'local', backend_kind: 'local', is_private: false, ...overrides,
  }
}

async function mountPanel(selected: AdminMediaEntry) {
  const w = mount(MediaDetailPanel, {
    props: {
      files: [selected], bulkMode: false, bulkSelected: new Set<string>(), bulkDownloading: false, spaces: [],
      selected, hasMultipleBackends: false, usage: [], usageLoading: false,
      bulkMoveTarget: '', showBulkMoveModal: false, confirmBulkDelete: false, showUsageModal: false,
      singleMoveTarget: '', showSingleMoveModal: false, confirmDelete: false,
    },
    global: { plugins: [i18n] },
    attachTo: document.body,
  })
  await flushPromises()
  return w
}

/** The next metadata read lets the user edit the file, so the File tab shows the visibility toggle. */
function editable() {
  api.getMediaMetadata.mockResolvedValueOnce({ alt_text: null, caption: null, focal: null, can_edit: true })
}

/** The visibility toggle sits on the File tab of the file details. */
async function openFileTab(w: VueWrapper) {
  await w.findAll('[role="tab"]').find(t => t.text() === 'File')!.trigger('click')
  await flushPromises()
}

describe('MediaDetailPanel visibility toggle', () => {
  // A private file's toggle takes the warning tint and text, which pass in every admin theme.
  it('draws a private file on the warning tint', async () => {
    editable()
    const w = await mountPanel(file({ is_private: true }))
    await openFileTab(w)
    const toggle = w.get('[data-testid="media-toggle-private-notes.pdf"]')
    expect(toggle.classes()).toEqual(expect.arrayContaining(['bg-admin-warning-soft', 'text-admin-warning-text']))
    expect(toggle.classes().filter(c => /amber/.test(c))).toEqual([])
  })

  // UnoCSS emits bg-transparent after the tint rules, so a second fill utility on the button wins over the state's fill.
  it.each([true, false])('gives the toggle one fill utility when is_private is %s', async isPrivate => {
    editable()
    const w = await mountPanel(file({ is_private: isPrivate }))
    await openFileTab(w)
    const fills = w.get('[data-testid="media-toggle-private-notes.pdf"]').classes().filter(c => /^bg-/.test(c))
    expect(fills).toHaveLength(1)
  })
})

describe('MediaDetailPanel edit right', () => {
  it('passes the edit right from the loaded metadata to the file details', async () => {
    const w = await mountPanel(file())
    expect(w.getComponent(MediaFileDetails).props('canEdit')).toBe(false)

    api.getMediaMetadata.mockResolvedValueOnce({ alt_text: null, caption: null, focal: null, can_edit: true })
    await w.setProps({ selected: file({ filename: 'other.pdf', url: '/media/other.pdf' }) })
    await flushPromises()
    expect(w.getComponent(MediaFileDetails).props('canEdit')).toBe(true)
  })

  it('keeps Encode, Move and Delete under the details', async () => {
    const w = await mountPanel(file())
    const details = w.getComponent(MediaFileDetails)
    expect(details.find('[data-testid="encode-single-media"]').exists()).toBe(true)
    expect(details.findAll('button').map(b => b.text())).toEqual(expect.arrayContaining(['Recent encodes', 'Encode', 'Delete']))
  })
})
